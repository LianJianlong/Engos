mod model;
mod inspection;
mod line_pair;
mod group_transform;
mod global_solver;
mod part_kernel;
use super::*;
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Coord, Intersects, LineString, MapCoords, MultiPolygon, Polygon,
    TriangulateEarcut, Validation,
};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};
type P = Coord<f64>;
type Region = MultiPolygon<f64>;
type Res<T> = Result<T, &'static str>;
fn p(x: f64, y: f64) -> P {
    Coord { x, y }
}
fn len(a: P) -> f64 {
    a.x.hypot(a.y)
}
fn unit(a: P) -> P {
    a * (1. / len(a).max(1e-10))
}
fn rot(a: P) -> P {
    p(-a.y, a.x)
}
fn polar(a: f64) -> P {
    p(a.cos(), a.sin())
}
fn near(a: P, b: P) -> bool {
    len(a - b) < 0.001
}
fn circle(c: P, r: f64, start: f64, span: f64, n: usize) -> Vec<P> {
    (0..=n)
        .map(|i| c + polar(start + span * i as f64 / n as f64) * r)
        .collect()
}
fn arc(a: P, b: P, c: P) -> Res<(P, f64, f64, f64)> {
    let (u, v) = (b - a, c - a);
    let det = 2. * (u.x * v.y - u.y * v.x);
    if !det.is_finite() || len(u) < 0.001 || len(v) < 0.001 || len(c - b) < 0.001
        || det.abs() <= 1e-10 * len(u) * len(v)
    {
        return Err("三点重复、共线或近共线，无法稳定确定圆弧");
    }
    let center = a + (rot(u) * len(v).powi(2) - rot(v) * len(u).powi(2)) * (1. / det);
    let angle = |q: P| (q.y - center.y).atan2(q.x - center.x);
    if !center.x.is_finite() || !center.y.is_finite() || !len(a - center).is_finite() {
        return Err("圆弧半径超出可计算范围");
    }
    let start = angle(a);
    let sweep = (angle(c) - start).rem_euclid(TAU);
    Ok((
        center,
        len(a - center),
        start,
        if det < 0. { sweep - TAU } else { sweep },
    ))
}
// Both ellipse axes are orthogonal; the third control point specifies the
// signed perpendicular distance, not a second arbitrary axis direction.
fn ellipse_axes(center: P, axis: P, width: P) -> Res<(P, f64, f64)> {
    let a = len(axis - center);
    if !a.is_finite() || a < 0.001 {
        return Err("椭圆第一半轴必须大于零");
    }
    let u = (axis - center) * (1. / a);
    let n = rot(u);
    let w = width - center;
    let b = w.x * n.x + w.y * n.y;
    if !b.is_finite() || b.abs() < 0.001 {
        return Err("椭圆第二半轴必须大于零");
    }
    Ok((u, a, b))
}

// A curved slot is a constant-width annular segment with round end caps.
// This is an analytical 2D definition sampled for the existing polygon kernel.
fn curved_slot(a: P, b: P, c: P, width: P) -> Res<Vec<P>> {
    let (center, radius, start, span) = arc(a, b, c)?;
    let half = len(width - c);
    if !half.is_finite() || half < 0.001 || half >= radius - 0.001 {
        return Err("弧槽半宽须大于零且小于中心线半径");
    }
    if span.abs() > PI && len(c - a) <= 2. * half + 0.001 {
        return Err("弧槽端部相交，请减小槽宽或圆弧角度");
    }
    let sign = span.signum();
    let end = start + span;
    let n = (128. * span.abs() / TAU).ceil().max(16.) as usize;
    let mut outline = circle(center, radius + half, start, span, n);
    outline.extend(circle(c, half, end, sign * PI, 64).into_iter().skip(1));
    outline.extend(circle(center, radius - half, end, -span, n).into_iter().skip(1));
    outline.extend(circle(a, half, start + sign * PI, sign * PI, 64).into_iter().skip(1));
    // Remove floating-point seam differences, then validate the closed polygon.
    *outline.last_mut().unwrap() = outline[0];
    let poly = Polygon::new(LineString(outline.clone()), vec![]);
    if !poly.is_valid() || poly.unsigned_area() <= 0.0001 {
        return Err("弧槽轮廓自交或退化");
    }
    Ok(outline)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Tool {
    #[default]
    Pick,
    Line,
    Rect,
    Center,
    Circle,
    Circle3,
    Ellipse,
    Arc,
    Slot,
    ArcSlot,
    Poly,
    Spline,
    Text,
    RefPoint,
    Dim,
    Trim,
    Path,
}
use Tool::*;
impl Tool {
    fn count(self) -> usize {
        match self {
            Arc | Spline | Slot | Circle3 | Ellipse => 3,
            ArcSlot => 4,
            Text | RefPoint => 1,
            _ => 2,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Pick => "选择",
            Line => "直线",
            Rect => "矩形",
            Center => "中心矩形",
            Circle => "圆",
            Circle3 => "三点圆",
            Ellipse => "椭圆",
            Arc => "圆弧",
            Slot => "直槽口",
            ArcSlot => "弧槽口",
            Poly => "多边形",
            Spline => "样条曲线",
            Text => "文字",
            RefPoint => "参考点",
            Dim => "智能尺寸",
            Trim => "剪裁实体",
            Path => "轮廓",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Pick => "单击轮廓选择 · 拖动控制点 · Delete 删除",
            Line => "逐点绘制 · 回到起点闭合 · 右键结束",
            Rect => "指定两个对角点",
            Center => "指定中心和角点",
            Circle => "指定圆心和圆周点",
            Circle3 => "指定圆周上三个非共线点",
            Ellipse => "指定中心、第一半轴端点、第二半轴宽度控制点",
            Arc => "依次选择起点、弧上点、终点",
            Slot => "依次选择两端圆心、槽宽控制点",
            ArcSlot => "指定中心线起点、弧上点、终点、槽宽控制点",
            Poly => "指定中心与首个顶点",
            Spline => "依次指定起点、控制点和终点",
            Text => "单击放置文字",
            RefPoint => "单击放置独立捕捉参考点；不参与面积/实体",
            Dim => "点击对象标注，在左侧修改尺寸",
            Trim => "点击线段，剪去相邻交点间的部分",
            Path => "",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Rule {
    #[default]
    Free,
    Horizontal,
    Vertical,
    Fixed,
    Parallel,
    Perp,
    Equal,
    Coincident,
    Concentric,
    // Directional local relations; tangent side is explicit relative to the
    // earlier line's start->end, not guessed on subsequent recomputations.
    Collinear,
    TangentLeft,
    TangentRight,
}
impl Rule {
    fn requires_reference(self)->bool {
        matches!(self,Self::Equal|Self::Coincident|Self::Concentric|Self::Parallel|Self::Perp|Self::Collinear|Self::TangentLeft|Self::TangentRight)
    }
    fn compatible(self, kind:Tool)->bool {
        match self {
            Self::Free|Self::Fixed=>true,
            Self::Equal=>matches!(kind,Line|Circle),
            Self::Concentric|Self::TangentLeft|Self::TangentRight=>kind==Circle,
            _=>kind==Line,
        }
    }
    fn target_kind(self,kind:Tool)->Tool {
        if matches!(self,Self::TangentLeft|Self::TangentRight){Line}else{kind}
    }
    fn tangent_side(self)->Option<f64> {
        match self {Self::TangentLeft=>Some(1.),Self::TangentRight=>Some(-1.),_=>None}
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Curve {
    #[serde(default)]
    id: Uuid,
    #[serde(default)]
    reference_id: Option<Uuid>,
    #[serde(default)]
    dimension_expr: Option<String>,
    kind: Tool,
    pts: Vec<P>,
    sides: usize,
    text: String,
    dim: bool,
    rule: Rule,
    reference: Option<usize>,
    construction: bool,
}
impl Curve {
    fn new(kind: Tool, pts: Vec<P>) -> Self {
        Self {
            id: Uuid::new_v4(), reference_id: None, dimension_expr: None,
            kind,
            pts,
            sides: 6,
            text: String::new(),
            dim: false,
            rule: Rule::Free,
            reference: None,
            construction: kind == RefPoint,
        }
    }
    fn sample(&self) -> Res<Vec<P>> {
        if self.pts.len() < self.kind.count()
            || self
                .pts
                .iter()
                .any(|q| !q.x.is_finite() || !q.y.is_finite())
        {
            return Err("无效的草图点");
        }

        let a = self.pts[0];
        if matches!(self.kind,Text|RefPoint) {
            return Ok(vec![a]);
        }
        let b = self.pts[1];
        let d = b - a;
        let r = len(d);
        if r < 0.001 {
            return Err("请指定不同的点");
        }
        Ok(match self.kind {
            Rect | Center => {
                let s = if self.kind == Center { a - d } else { a };
                if (s.x - b.x).abs() < 0.001 || (s.y - b.y).abs() < 0.001 {
                    return Err("矩形不能为零宽或零高");
                }
                vec![s, p(b.x, s.y), b, p(s.x, b.y), s]
            }
            Circle | Poly => {
                if self.kind == Poly && !(3..=128).contains(&self.sides) {
                    return Err("多边形边数超出范围");
                }
                let mut v = circle(
                    a,
                    r,
                    d.y.atan2(d.x),
                    TAU,
                    if self.kind == Circle { 128 } else { self.sides },
                );
                *v.last_mut().unwrap() = b;
                v[0] = b;
                v
            }
            Circle3 => {
                let (center, radius, start, _) = arc(a, b, self.pts[2])?;
                let mut v = circle(center, radius, start, TAU, 128);
                v[0] = a;
                *v.last_mut().unwrap() = a;
                v
            }
            Ellipse => {
                let (u, ra, rb) = ellipse_axes(a, b, self.pts[2])?;
                let mut v: Vec<_> = (0..=256).map(|i| {
                    let t = TAU * i as f64 / 256.;
                    a + u * (ra * t.cos()) + rot(u) * (rb * t.sin())
                }).collect();
                v[0] = b;
                *v.last_mut().unwrap() = b;
                v
            }
            ArcSlot => curved_slot(a, b, self.pts[2], self.pts[3])?,
            Arc => {
                let (c, r, start, span) = arc(a, b, self.pts[2])?;
                let mut v = circle(c, r, start, span, 64);
                v[0] = a;
                v[64] = self.pts[2];
                v
            }
            Slot => {
                let w = len(self.pts[2] - b);
                if w < 0.001 {
                    return Err("槽宽必须大于零");
                }
                let t = d.y.atan2(d.x);
                let mut v = circle(b, w, t - PI / 2., PI, 32);
                v.extend(circle(a, w, t + PI / 2., PI, 32));
                v.push(v[0]);
                v
            }
            Spline => (0..=48)
                .map(|i| {
                    let t = i as f64 / 48.;
                    a * (1. - t).powi(2) + b * (2. * t * (1. - t)) + self.pts[2] * t * t
                })
                .collect(),
            _ => self.pts.clone(),
        })
    }
    // Derived snap points are transient. Never expose them as editable handles.
    fn landmarks(&self, path: &[P], mut offer: impl FnMut(P, &'static str)) {
        if path.is_empty() {
            return;
        }
        match self.kind {
            Line | Rect | Center | Path | Poly => {
                for edge in path.windows(2) {
                    offer(edge[0], "端点");
                    offer((edge[0] + edge[1]) * 0.5, "中点");
                }
                if matches!(self.kind, Rect | Center) {
                    offer((path[0] + path[2]) * 0.5, "中心");
                }
            }
            Circle => {
                let center = self.pts[0];
                let r = len(self.pts[1] - center);
                for delta in [p(r, 0.), p(-r, 0.), p(0., r), p(0., -r)] {
                    offer(center + delta, "象限点");
                }
            }
            Ellipse => {
                if let Ok((u, a, b)) = ellipse_axes(self.pts[0], self.pts[1], self.pts[2]) {
                    let center = self.pts[0];
                    offer(center, "中心");
                    for d in [u * a, u * -a, rot(u) * b, rot(u) * -b] {
                        offer(center + d, "轴端点");
                    }
                }
            }
            Circle3 => {
                if let Ok((center, r, _, _)) = arc(self.pts[0], self.pts[1], self.pts[2]) {
                    offer(center, "圆心");
                    for delta in [p(r, 0.), p(-r, 0.), p(0., r), p(0., -r)] {
                        offer(center + delta, "象限点");
                    }
                }
            }
            Arc | ArcSlot => {
                if let Ok((center, r, start, span)) = arc(self.pts[0], self.pts[1], self.pts[2]) {
                    offer(center, "圆心");
                    offer(center + polar(start + span * 0.5) * r, "弧中点");
                }
            }
            _ => {}
        }
    }

    fn measure(&self) -> f64 {
        if self.pts.len() < self.kind.count() || self.pts.len() < 2 { return 0.; }
        let a = self.pts[0];
        let b = self.pts[1];
        match self.kind {
            Arc | ArcSlot => arc(a, b, self.pts[2]).map_or(0., |t| t.1),
            Circle3 => arc(a, b, self.pts[2]).map_or(0., |t| 2. * t.1),
            Circle | Ellipse => 2. * len(b - a),
            Rect | Center => (b.x - a.x).abs() * if self.kind == Center { 2. } else { 1. },
            _ => len(b - a),
        }
    }
    fn set_line_angle(&mut self, degrees:f64) -> Res<()> {
        if self.kind != Line || !matches!(self.rule,Rule::Free|Rule::Equal|Rule::Coincident) {
            return Err("该对象方向受几何关系控制；请先解除方向关系");
        }
        if !degrees.is_finite() || degrees.abs()>360. {return Err("直线角度须在±360°");}
        self.pts[1]=self.pts[0]+polar(degrees.to_radians())*self.measure();
        Ok(())
    }
    fn resize(&mut self, n: f64) {
        let a = self.pts[0];
        let ratio = n / self.measure().max(0.001);
        if self.kind == Ellipse {
            // Diameter A may be changed without scaling diameter B.
            self.pts[1] = a + (self.pts[1] - a) * ratio;
            return;
        }
        if self.kind == ArcSlot {
            if let Ok((center, _, _, _)) = arc(a, self.pts[1], self.pts[2]) {
                let width_offset = self.pts[3] - self.pts[2];
                for pt in &mut self.pts[..3] { *pt = center + (*pt - center) * ratio; }
                self.pts[3] = self.pts[2] + width_offset;
            }
            return;
        }
        if matches!(self.kind, Rect | Center) {
            let scale = if self.kind == Center { 2. } else { 1. };
            self.pts[1].x = a.x + (self.pts[1].x - a.x).signum() * n / scale;
            return;
        }
        let origin = if matches!(self.kind, Arc | Circle3) {
            arc(a, self.pts[1], self.pts[2]).map_or(a, |v| v.0)
        } else {
            a
        };
        for pt in &mut self.pts {
            *pt = origin + (*pt - origin) * ratio;
        }
    }
}
// Independent local geometric freedom with earlier references held fixed.
// This is not a global Jacobian rank: implicit wire contacts and unknown
// curve families make a whole-sketch sum misleading.
fn local_freedom(c: &Curve) -> Option<usize> {
    if c.kind == Text { return None; }
    if c.rule == Rule::Fixed { return Some(0); }
    let base: usize = match c.kind {
        Line | Rect | Center => 4,
        Circle => 3,
        RefPoint => 2,
        Ellipse => 5,
        _ => return None,
    };
    let relation = match c.rule {
        Rule::Horizontal | Rule::Vertical | Rule::Parallel | Rule::Perp | Rule::Equal | Rule::TangentLeft | Rule::TangentRight => 1,
        Rule::Coincident | Rule::Concentric | Rule::Collinear => 2,
        _ => 0,
    };
    Some(base.saturating_sub(relation + usize::from(c.dimension_expr.is_some())))
}

fn enforce_fixed_points(old: &Drawing, next: &Drawing) -> Res<()> {
    for c in &next.curves {
        if c.rule == Rule::Fixed {
            if let Some(previous) = old.curves.iter().find(|v| v.id == c.id && v.rule == Rule::Fixed) {
                if previous.pts != c.pts || previous.kind != c.kind {
                    return Err("固定约束冲突：请先解除固定关系再改变几何");
                }
            }
        }
    }
    Ok(())
}
fn solve(cs: &mut [Curve]) -> Res<()> {
    let mut ids = std::collections::HashSet::new();
    for c in cs.iter_mut() {
        if c.id.is_nil() { c.id = Uuid::new_v4(); }
        if !ids.insert(c.id) { return Err("草图图元 ID 重复"); }
    }
    for i in 0..cs.len() {
        let (prior, rest) = cs.split_at_mut(i);
        let c = &mut rest[0];
        // Validate loaded or edited control points before indexing or referencing.
        c.sample()?;
        if matches!(c.kind,Text|RefPoint) {
            if c.kind == Text && c.rule != Rule::Free { return Err("文字不支持几何约束"); }
            if c.kind == RefPoint {
                if !matches!(c.rule,Rule::Free|Rule::Fixed) {return Err("参考点只支持自由或固定关系");}
                c.construction=true;c.dim=false;c.reference=None;c.reference_id=None;
            }
            continue;
        }
        let a = c.pts[0];
        let d = c.pts[1] - a;
        let requires_ref = c.rule.requires_reference();
        let target = if requires_ref {
            let index = if let Some(id) = c.reference_id { prior.iter().position(|v| v.id == id) } else { c.reference };
            let index = index.ok_or("几何约束引用对象不存在或顺序无效")?;
            let target = prior.get(index).filter(|target| target.kind == c.rule.target_kind(c.kind))
                .ok_or("请先选择较早创建且类型兼容的参考对象")?;
            c.reference = Some(index);
            c.reference_id = Some(target.id);
            Some(target)
        } else {
            c.reference = None;
            c.reference_id = None;
            None
        };
        let reference = || target.ok_or("未选择参考对象");
        if !c.rule.compatible(c.kind) { return Err("该对象不支持选定的几何约束"); }
        match c.rule {
            Rule::Horizontal => c.pts[1] = a + p(len(d) * d.x.signum(), 0.),
            Rule::Vertical => c.pts[1] = a + p(0., len(d) * d.y.signum()),
            Rule::Coincident | Rule::Concentric => {
                let t = reference()?;
                let dst = if c.rule == Rule::Concentric {
                    t.pts[0]
                } else {
                    *t.pts.last().unwrap()
                };
                for v in &mut c.pts {
                    *v = *v + (dst - a);
                }
            }
            Rule::Equal => {
                let n = reference()?.measure();
                c.resize(n);
            }
            Rule::Collinear | Rule::TangentLeft | Rule::TangentRight => {
                // The supporting infinite line is the datum, even if its visible
                // finite segment is shorter than the projected contact point.
                let t=reference()?;
                let v=t.pts[1]-t.pts[0];
                let length=len(v);
                if !length.is_finite() || length<0.001{return Err("参照直线长度无效");}
                let u=v*(1./length);let n=rot(u);
                let from=a-t.pts[0];
                let projection=t.pts[0]+u*(from.x*u.x+from.y*u.y);
                if let Some(side)=c.rule.tangent_side(){
                    let radius=len(d);
                    // Anchor the first sampled polygon vertex at the exact
                    // analytic tangency contact, rather than approximating it.
                    c.pts[0]=projection+n*(side*radius);
                    c.pts[1]=projection;
                }else{
                    let sign=if u.x*d.x+u.y*d.y<0.{-1.}else{1.};
                    c.pts[0]=projection;c.pts[1]=projection+u*(len(d)*sign);
                }
            }
            Rule::Parallel | Rule::Perp => {
                let t = reference()?;
                let mut u = unit(t.pts[1] - t.pts[0]);
                if c.rule == Rule::Perp {
                    u = rot(u)
                }
                if u.x * d.x + u.y * d.y < 0. {
                    u = u * (-1.)
                }
                c.pts[1] = a + u * len(d);
            }
            _ => {}
        }
        if c.kind == Ellipse {
            let (axis, _, b) = ellipse_axes(c.pts[0], c.pts[1], c.pts[2])?;
            c.pts[2] = c.pts[0] + rot(axis) * b;
        }
        c.sample()?;
    }
    Ok(())
}

fn region(cs: &[Curve]) -> Res<Region> {
    let mut paths = Vec::new();
    for c in cs.iter().filter(|c| !c.construction && !matches!(c.kind,Text|RefPoint)) {
        paths.push(c.sample()?);
    }
    let mut area = MultiPolygon(vec![]);
    let mut boundaries: Vec<LineString<f64>> = vec![];
    while let Some(mut ring) = paths.pop() {
        while !near(ring[0], *ring.last().unwrap()) {
            let end = *ring.last().unwrap();
            let candidates: Vec<usize> = paths.iter().enumerate()
                .filter(|(_,v)| near(v[0], end) || near(*v.last().unwrap(), end))
                .map(|(i,_)| i).collect();
            if candidates.len() > 1 { return Err("轮廓端点有多个分支，请明确闭合边界"); }
            let i = *candidates.first().ok_or("轮廓未闭合。请连接端点，或将辅助线设为构造线")?;
            let mut v = paths.remove(i);
            if !near(v[0], end) {
                v.reverse()
            }
            ring.extend_from_slice(&v[1..]);
        }
        if ring.len() < 4 {
            return Err("轮廓面积不足");
        }
        *ring.last_mut().unwrap() = ring[0];
        let poly = Polygon::new(LineString(ring), vec![]);
        if !poly.is_valid() || poly.unsigned_area() < 0.0001 {
            return Err("轮廓自交或面积为零，请检查草图");
        }
        // Even-odd nested loops define holes; touching or crossing boundaries
        // are ambiguous instead of silently cancelling area through XOR.
        if boundaries.iter().any(|b| b.intersects(poly.exterior())) {
            return Err("闭合轮廓互相接触、相交或重复；请明确裁剪后再生成实体");
        }
        boundaries.push(poly.exterior().clone());
        area = area.xor(&poly);
    }
    if area.unsigned_area() < 0.0001 {
        return Err("未找到有效闭合轮廓");
    }
    Ok(area)
}
#[derive(Clone, Serialize, Deserialize)]
struct Layer {
    lo: f64,
    hi: f64,
    area: Region,
}
#[derive(Clone, Serialize, Deserialize)]
struct Body(Vec<Layer>);
pub(super) const KEY: &str = "engcraft.profile.v1";
fn mm(x: FixedLength) -> f64 {
    x.as_nm() as f64 / 1e6
}
fn origin(e: &EngineeringEntity) -> P {
    p(mm(e.origin.x), mm(e.origin.y))
}
fn box_region(w: f64, h: f64) -> Region {
    MultiPolygon(vec![geo::Rect::new(p(0., 0.), p(w, h)).to_polygon()])
}
impl Body {
    fn load(e: &EngineeringEntity) -> Res<Self> {
        if e.is_reference_geometry() {
            return Err("参照网格无法编辑实体特征");
        }
        if let Some(data) = e.property_overrides.get(KEY) {
            let body:Self=serde_json::from_str(data).map_err(|_| "轮廓数据损坏")?;
            body.validate_layers()?;
            return Ok(body);
        }
        if e.cylinder.is_some() || !e.openings.is_empty() {
            return Err("请选择拉伸体或无洞口的长方体");
        }
        Ok(Self::solid(
            box_region(mm(e.dims.length), mm(e.dims.width)),
            mm(e.dims.height),
        ))
    }
    fn solid(area: Region, h: f64) -> Self {
        Self(vec![Layer {
            lo: 0.,
            hi: h,
            area,
        }])
    }
    fn height(&self) -> f64 {
        self.0.last().unwrap().hi
    }
    fn volume(&self) -> f64 {
        self.0
            .iter()
            .map(|l| l.area.unsigned_area() * (l.hi - l.lo))
            .sum()
    }
    fn cut(&self, tool: &Region, depth: f64) -> Res<Self> {
        let z = (self.height() - depth).max(0.);
        let mut out = vec![];
        for l in &self.0 {
            if l.lo < z {
                out.push(Layer {
                    hi: l.hi.min(z),
                    ..l.clone()
                });
            }
            if l.hi > z {
                let a = l.area.difference(tool);
                if a.unsigned_area() > 1e-5 {
                    out.push(Layer {
                        lo: l.lo.max(z),
                        hi: l.hi,
                        area: a,
                    });
                }
            }
        }
        let result = Self(out);
        if result.0.is_empty() {
            return Err("切除会移除整个实体");
        }
        if self.volume() - result.volume() < 1e-5 {
            return Err("切除轮廓与目标没有相交");
        }
        Ok(result)
    }
    fn validate_layers(&self) -> Res<()> {
        if self.0.is_empty(){return Err("实体没有有效轮廓层")}
        let mut last=None;
        for l in &self.0 {
            if !l.lo.is_finite() || !l.hi.is_finite() || l.hi<=l.lo || last.is_some_and(|z:f64|z-l.lo>1e-6){
                return Err("轮廓层高度无效或相互重叠");
            }
            if l.area.bounding_rect().is_none() || l.area.0.is_empty() || l.area.0.iter().any(|poly|poly.exterior().0.len()<4) || !l.area.unsigned_area().is_finite() || l.area.unsigned_area()<=0. {
                return Err("轮廓层缺少有效截面");
            }
            last=Some(l.hi);
        }
        Ok(())
    }
    fn store(&self, e: &mut EngineeringEntity) -> Res<()> {
        self.validate_layers()?;
        let bounds = self.0.iter().map(|l|l.area.bounding_rect().ok_or("实体缺少有效轮廓")).collect::<Res<Vec<_>>>()?;
        let low = p(
            bounds
                .iter()
                .map(|r| r.min().x)
                .fold(f64::INFINITY, f64::min),
            bounds
                .iter()
                .map(|r| r.min().y)
                .fold(f64::INFINITY, f64::min),
        );
        let high = p(
            bounds
                .iter()
                .map(|r| r.max().x)
                .fold(f64::NEG_INFINITY, f64::max),
            bounds
                .iter()
                .map(|r| r.max().y)
                .fold(f64::NEG_INFINITY, f64::max),
        );
        let mut local = self.clone();
        let mut footprint = MultiPolygon(vec![]);
        let mut surface = 0.;
        for layer in &mut local.0 {
            layer.area = layer.area.map_coords(|q| q - low);
            footprint = footprint.union(&layer.area);
            for poly in &layer.area.0 {
                for line in rings(poly) {
                    surface += line.0.windows(2).map(|w| len(w[0] - w[1])).sum::<f64>()
                        * (layer.hi - layer.lo);
                }
            }
        }
        for (i, l) in local.0.iter().enumerate() {
            for j in [i.checked_sub(1), Some(i + 1)] {
                surface += match j.and_then(|k| local.0.get(k)) {
                    Some(adj) if adj.hi == l.lo || adj.lo == l.hi => {
                        l.area.difference(&adj.area).unsigned_area()
                    }
                    _ => l.area.unsigned_area(),
                };
            }
        }
        let fixed = |v: f64| FixedLength::from_nm((v * 1e6).round() as i128);
        let start = origin(e) + low;
        e.origin.x = fixed(start.x);
        e.origin.y = fixed(start.y);
        e.dims.length = fixed(high.x - low.x);
        e.dims.width = fixed(high.y - low.y);
        e.dims.height = fixed(self.height());
        e.property_overrides.insert(
            KEY.into(),
            serde_json::to_string(&local).map_err(|_| "轮廓序列化失败")?,
        );
        for (key, value) in [
            ("cad.volume_m3", self.volume() / 1e9),
            ("cad.area_m2", footprint.unsigned_area() / 1e6),
            ("cad.surface_m2", surface / 1e6),
        ] {
            e.property_overrides
                .insert(key.into(), format!("{value:.12}"));
        }
        Ok(())
    }
}

fn rings(poly: &Polygon) -> impl Iterator<Item = &LineString> {
    std::iter::once(poly.exterior()).chain(poly.interiors())
}
fn bevel(r: &LineString, amount: f64, round: bool) -> Res<LineString> {
    let n = r.0.len() - 1;
    let mut pts = vec![];
    for i in 0..n {
        let a = r.0[i];
        let u = r.0[(i + n - 1) % n] - a;
        let v = r.0[(i + 1) % n] - a;
        let (l, h) = (unit(u), unit(v));
        let half = (l.x * h.x + l.y * h.y).clamp(-1., 1.).acos() / 2.;
        if half.sin() < 1e-8 || half.cos() < 1e-8 {
            pts.push(a);
            continue;
        }
        let t = if round { amount / half.tan() } else { amount };
        if t * 2. >= len(u).min(len(v)) {
            return Err("圆角或倒角尺寸过大，请减小尺寸");
        }
        if round {
            let c = a + unit(l + h) * (amount / half.sin());
            let from = a + l * t - c;
            let end = a + h * t - c;
            let start = from.y.atan2(from.x);
            let span = (end.y.atan2(end.x) - start + PI).rem_euclid(TAU) - PI;
            pts.extend(circle(c, amount, start, span, 12));
        } else {
            pts.extend([a + l * t, a + h * t])
        }
    }
    pts.push(pts[0]);
    Ok(LineString(pts))
}
fn corners(area: &Region, r: f64, round: bool) -> Res<Region> {
    let mut out = vec![];
    for poly in &area.0 {
        let result = Polygon::new(bevel(poly.exterior(), r, round)?, poly.interiors().to_vec());
        if !result.is_valid() {
            return Err("尺寸会使轮廓自交");
        }
        out.push(result);
    }
    Ok(MultiPolygon(out))
}

// Render native openings using the same physical opening validator as QTO.
// Each horizontal interval holds the actual material polygon, not the host bbox.
fn native_opening_body(e:&EngineeringEntity)->Res<Body>{
    if e.openings.is_empty()||e.openings.len()>64{return Err("原生洞口不在本批显示范围");}
    eng_qto::opening::opening_measure(e).map_err(|_|"原生洞口未核定")?;
    let (l,w,h)=(mm(e.dims.length),mm(e.dims.width),mm(e.dims.height));
    let mut zs=vec![0.,h];
    if e.category==EntityCategory::BimWall{
        for op in &e.openings{zs.extend([mm(op.sill_height),mm(op.sill_height)+mm(op.height)]);}
    }
    zs.sort_by(f64::total_cmp);zs.dedup();
    let mut layers=Vec::new();
    for z in zs.windows(2){
        let mid=(z[0]+z[1])*0.5;
        let mut area=box_region(l,w);
        for op in &e.openings{
            let x=mm(op.offset_x);let x1=x+mm(op.width);
            let q=mm(op.sill_height);let q1=q+mm(op.height);
            let (y0,y1)=if e.category==EntityCategory::BimWall{
                if mid<=q||mid>=q1{continue;}(0.,w)
            }else{(q,q1)};
            let cut=MultiPolygon(vec![geo::Rect::new(p(x,y0),p(x1,y1)).to_polygon()]);
            area=area.difference(&cut);
        }
        if !area.0.is_empty()&&area.unsigned_area()>0.{layers.push(Layer{lo:z[0],hi:z[1],area});}
    }
    let body=Body(layers);body.validate_layers()?;Ok(body)
}
pub(super) fn paint(
    e: &EngineeringEntity,
    painter: &egui::Painter,
    project: impl Fn(f32, f32, f32) -> (egui::Pos2, f32),
    base: [f32; 3],
    limit: f32,
    color: Color32,
    wire: bool,
) -> bool {
    if let Ok(Some(ev))=eng_bim::KernelBrepEvidence::from_entity(e){if limit as f64+0.00001>=mm(e.dims.height){if let Some(mesh)=&ev.display_mesh{if let Ok(points)=mesh.verified_points(e,ev.volume_mm3){return exchange::paint_points(&points,&mesh.triangles,painter,project,base,limit,color,wire,true);}}}}
    if let Some(data) = e.property_overrides.get(exchange::MESH) {
        return exchange::paint(data, painter, project, base, limit, color, wire);
    }
    let candidate=if e.property_overrides.contains_key(KEY){Body::load(e)}
        else if !e.openings.is_empty(){native_opening_body(e)}
        else{return false;};
    let Ok(body)=candidate else{return false;};
    let proj = |q: P, z: f64| {
        project(
            base[0] + q.x as f32,
            base[1] + q.y as f32,
            base[2] + z as f32,
        )
    };
    let mut faces = Vec::new();
    let mut edges = Vec::new();
    let top = proj(p(0., 0.), 1.).1 <= proj(p(0., 0.), 0.).1;
    for (i, l) in body.0.iter().enumerate() {
        let h = l.hi.min(limit as f64);
        if h <= l.lo {
            continue;
        }
        let adj = if top {
            body.0.get(i + 1).filter(|a| a.lo == h && h < limit as f64)
        } else {
            i.checked_sub(1)
                .map(|k| &body.0[k])
                .filter(|a| a.hi == l.lo)
        };
        let cap = if let Some(neighbor) = adj {
            l.area.difference(&neighbor.area)
        } else {
            l.area.clone()
        };
        let z = if top { h } else { l.lo };
        if !wire {
            for poly in &cap.0 {
                for t in poly.earcut_triangles_iter() {
                    let v = t.to_array().map(|q| proj(q, z));
                    faces.push((
                        (v[0].1 + v[1].1 + v[2].1) / 3.,
                        v.map(|a| a.0).to_vec(),
                        color,
                    ));
                }
            }
        }
        for poly in &l.area.0 {
            for ring in rings(poly) {
                for w in ring.0.windows(2) {
                    let [a, b, c, d] = [
                        proj(w[0], l.lo),
                        proj(w[1], l.lo),
                        proj(w[1], h),
                        proj(w[0], h),
                    ];
                    let dir = unit(w[1] - w[0]);
                    let shade = (0.68 + 0.19 * dir.x.abs()) as f32;
                    if !wire {
                        faces.push((
                            (a.1 + b.1 + c.1 + d.1) / 4.,
                            vec![a.0, b.0, c.0, d.0],
                            color.gamma_multiply(shade),
                        ));
                    }
                    edges.push([if top { c.0 } else { a.0 }, if top { d.0 } else { b.0 }]);
                    if wire {
                        edges.extend([[a.0, b.0], [c.0, d.0], [a.0, d.0]]);
                    }
                }
            }
        }
    }
    faces.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, pts, fill) in faces {
        crate::viewport::safe_face(painter,pts,fill,Stroke::NONE);
    }
    for edge in edges {
        if edge[0].distance_sq(edge[1])>1e-8{painter.line_segment(edge, Stroke::new(0.9_f32, Color32::from_rgb(35, 76, 108)));}
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Op {
    #[default]
    None,
    Boss,
    Revolve,
    Sweep,
    Loft,
    Rib,
    Cut,
    Hole,
    Shell,
    Fillet,
    Chamfer,
    Draft,
    Pattern,
    CircularPattern,
    RectangularPattern,
    Mirror,
    Split,
    Merge,
    Subtract,
    Intersect,
}
impl Op {
    fn title(self) -> &'static str {
        match self {
            Op::None => "草图",
            Op::Boss => "拉伸凸台",
            Op::Revolve => "旋转凸台",
            Op::Sweep => "扫描",
            Op::Loft => "放样",
            Op::Rib => "筋",
            Op::Cut => "拉伸切除",
            Op::Hole => "直孔",
            Op::Shell => "抽壳",
            Op::Fillet => "圆角",
            Op::Chamfer => "倒角",
            Op::Draft => "拔模",
            Op::Pattern => "线性阵列",
            Op::CircularPattern => "圆周阵列",
            Op::RectangularPattern => "矩形实体阵列",
            Op::Mirror => "镜像",
            Op::Split => "水平分割实体",
            Op::Merge => "合并实体",
            Op::Subtract => "实体差集",
            Op::Intersect => "实体交集",
        }
    }
}
/// Orthogonal sketch plane; coordinates U/V are local to the plane. Offset is
/// the missing world axis coordinate (Z/Y/X), not a guessed entity elevation.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
enum SketchPlane{#[default]XY,XZ,YZ}
impl SketchPlane{
    fn is_xy(&self)->bool{*self==Self::XY}
    fn code(self)->&'static str{match self{Self::XY=>"XY",Self::XZ=>"XZ",Self::YZ=>"YZ"}}
    fn normal(self)->&'static str{match self{Self::XY=>"+Z",Self::XZ=>"−Y",Self::YZ=>"+X"}}
    fn offset_axis(self)->&'static str{match self{Self::XY=>"Z",Self::XZ=>"Y",Self::YZ=>"X"}}
    fn world(self,q:P,offset:f64)->[f64;3]{match self{Self::XY=>[q.x,q.y,offset],Self::XZ=>[q.x,offset,q.y],Self::YZ=>[offset,q.x,q.y]}}
}
/// In-plane rigid transform: historical XY fields carry U/V offsets for the
/// new planes as well; legacy XY JSON remains exactly unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct XYFrame {
    origin_x_mm: f64,
    origin_y_mm: f64,
    rotation_deg: f64,
}
impl XYFrame {
    fn is_identity(&self) -> bool { *self == Self::default() }
    fn valid(&self) -> bool {
        self.origin_x_mm.is_finite() && self.origin_y_mm.is_finite()
            && self.origin_x_mm.abs() <= 1e7 && self.origin_y_mm.abs() <= 1e7
            && self.rotation_deg.is_finite() && self.rotation_deg.abs() <= 360.
    }
    fn basis(&self) -> (f64,f64) {
        let (sin,cos) = self.rotation_deg.to_radians().sin_cos();
        let snap=|v:f64| if v.abs()<1e-12 {0.} else if (v.abs()-1.).abs()<1e-12 {v.signum()} else {v};
        (snap(sin),snap(cos))
    }
    fn to_world(&self, q:P) -> P {
        if self.is_identity() { return q; }
        let (sin,cos)=self.basis();
        p(self.origin_x_mm+cos*q.x-sin*q.y,self.origin_y_mm+sin*q.x+cos*q.y)
    }
    fn to_local(&self, q:P) -> P {
        if self.is_identity() { return q; }
        let (sin,cos)=self.basis(); let d=q-p(self.origin_x_mm,self.origin_y_mm);
        p(cos*d.x+sin*d.y,-sin*d.x+cos*d.y)
    }
    fn region_to_world(&self, area:Region) -> Region {
        if self.is_identity() { area } else { area.map_coords(|q|self.to_world(q)) }
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Drawing {
    #[serde(default)]
    id: Uuid,
    #[serde(default = "default_sketch_name")]
    name: String,
    #[serde(default)]
    version: u64,
    #[serde(default)]
    params: eng_core::ExactParamStore,
    curves: Vec<Curve>,
    z: f64,
    #[serde(default,skip_serializing_if="SketchPlane::is_xy")]
    plane:SketchPlane,
    #[serde(default, skip_serializing_if = "XYFrame::is_identity")]
    frame: XYFrame,
    #[serde(default,skip_serializing_if="Option::is_none")]
    nrm2_intent: Option<eng_qto::nrm2::Intent>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    steel_intent:Option<eng_qto::nrm2_steel::Intent>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    global_constraints:Option<global_solver::State>,
}
fn default_sketch_name() -> String { "工作草图".into() }
impl Default for Drawing {
    fn default() -> Self {
        Self { id: Uuid::new_v4(), name: default_sketch_name(), version: 0, params: Default::default(), curves: Vec::new(), z: 0., plane:SketchPlane::XY, frame: Default::default(), nrm2_intent:None,steel_intent:None,global_constraints:None }
    }
}
fn supports_dimension_expression(c: &Curve) -> bool {
    matches!(c.kind, Line | Rect | Center | Circle | Ellipse)
        && matches!(c.rule, Rule::Free | Rule::Horizontal | Rule::Vertical | Rule::Parallel | Rule::Perp | Rule::Coincident | Rule::Concentric | Rule::Collinear | Rule::TangentLeft | Rule::TangentRight)
}
fn validate_drawing(d: &mut Drawing) -> Res<()> {
    if (d.nrm2_intent.is_some()&&d.steel_intent.is_some())||d.steel_intent.as_ref().is_some_and(|i|!i.valid())||d.nrm2_intent.as_ref().is_some_and(|i|!i.valid()){return Err("NRM2设计意向字段超界");}
    if d.id.is_nil() { d.id = Uuid::new_v4(); }
    if d.name.trim().is_empty() || d.name.len() > 200 || !d.z.is_finite() || d.z.abs() > 1e7 {
        return Err("草图名称或 XY 标高无效");
    }
    if !d.frame.valid() { return Err("工作平面坐标无效：XY偏移须在±10000000mm，旋转角须在±360°"); }
    if d.params.defs.len() > 128 || d.params.defs.values().any(|p| p.unit != "mm") {
        return Err("当前草图最多128个毫米参数，不支持混合单位");
    }
    d.params.evaluate_all().map_err(|_| "草图参数表达式、引用或计算无效")?;
    if d.global_constraints.is_some(){return global_solver::validate(d);}
    for c in &mut d.curves {
        if let Some(expr) = &c.dimension_expr {
            if !supports_dimension_expression(c) { return Err("当前图元或约束不支持尺寸表达式"); }
            c.sample()?;
            let value = d.params.eval_expr(expr).map_err(|_| "尺寸表达式引用或计算无效")?;
            let value: f64 = value.to_string().parse().map_err(|_| "尺寸数值超出范围")?;
            if !value.is_finite() || !(0.01..=1e7).contains(&value) { return Err("表达式尺寸必须在 0.01–10000000 mm"); }
            if (c.measure() - value).abs() > 1e-8 { c.resize(value); }
        }
    }
    solve(&mut d.curves)?;
    Ok(())
}
#[derive(Clone,Debug,PartialEq)]
struct SketchTransform {
    delta: P,
    pivot: P,
    angle_deg: f64,
    count: usize,
    other: Option<Uuid>,
    corner_size: f64,
    start_endpoint: bool,
    members: Vec<Uuid>,
    mirror_a: P,
    mirror_b: P,
    rows: usize,
    columns: usize,
}
impl Default for SketchTransform {
    fn default()->Self { Self{delta:p(1000.,0.),pivot:p(0.,0.),angle_deg:90.,count:4,other:None,corner_size:100.,start_endpoint:false,members:Vec::new(),mirror_a:p(0.,0.),mirror_b:p(0.,1000.),rows:2,columns:2} }
}
#[derive(Clone)]
struct SketchTransformPreview {
    name: &'static str,
    selection: usize,
    input: SketchTransform,
    before: Drawing,
    after: Drawing,
}
const SKETCH_TRANSFORMS: [&str;4]=["移动草图对象","复制草图对象","旋转草图对象","草图圆周阵列"];
const SKETCH_PAIR_EDITS: [&str;4]=["两线圆角","两线倒角","延伸至直线边界","修剪至直线边界"];
fn is_sketch_pair_edit(name:&str)->bool { SKETCH_PAIR_EDITS.contains(&name) }
const SKETCH_GROUP_EDITS: [&str;4]=["集合移动","集合复制","任意直线镜像","矩形草图阵列"];
fn is_sketch_group_edit(name:&str)->bool { SKETCH_GROUP_EDITS.contains(&name) }
fn is_sketch_transform(name:&str)->bool { SKETCH_TRANSFORMS.contains(&name)||is_sketch_pair_edit(name)||is_sketch_group_edit(name) }

type FeaturePreviewKey=(Op,Option<Uuid>,u32,[u64;19],bool,bool,Uuid,u64,Option<Uuid>);
pub(super) struct Cad {
    drawing: Drawing,
    saved: Drawing,
    archive: Vec<Drawing>,
    storage_error: Option<String>,
    needs_id_migration: bool,
    parameter_name: String,
    parameter_expression: String,
    binding_expression: String,
    binding_target: Option<Uuid>,
    sketch_name_draft: String,
    undo: Vec<Drawing>,
    redo: Vec<Drawing>,
    editing: bool,
    tool: Tool,
    points: Vec<P>,
    selected: Option<usize>,
    pending_edit: Option<&'static str>,
    sketch_transform: SketchTransform,
    sketch_transform_preview: Option<SketchTransformPreview>,
    global_draft:Option<global_solver::Draft>,
    part_draft:Option<part_kernel::Draft>,
    axis_y: bool,
    drag: Option<(usize, usize)>,
    zoom: f32,
    pan: Vec2,
    fit: bool,
    snap: f64,
    sides: usize,
    text: String,
    op: Op,
    region_index: Option<usize>,
    elevation: f64,
    depth: f64,
    size: f64,
    through: bool,
    reverse: bool,
    hole: P,
    spacing: f64,
    count: usize,
    message: String,
    preview: Option<EngineeringEntity>,
    preview_error: Option<String>,
    preview_key: Option<FeaturePreviewKey>,
    model: model::Model,
}
impl Default for Cad {
    fn default() -> Self {
        Self {
            drawing: Drawing {
                z: 300.,
                ..Default::default()
            },
            saved: Default::default(),
            archive: Vec::new(),
            storage_error: None,
            needs_id_migration: false,
            parameter_name: String::new(), parameter_expression: String::new(), binding_expression: String::new(),
            binding_target: None, sketch_name_draft: default_sketch_name(),
            undo: vec![],
            redo: vec![],
            editing: false,
            tool: Pick,
            points: vec![],
            selected: None,
            pending_edit: None,
            sketch_transform: SketchTransform::default(),
            sketch_transform_preview: None,global_draft:None,part_draft:None,
            axis_y: false,
            drag: None,
            zoom: 0.06,
            pan: Vec2::ZERO,
            fit: true,
            snap: 10.,
            sides: 6,
            text: "注释".into(),
            op: Op::None,
            region_index: None,
            elevation: 300.,
            depth: 1000.,
            size: 25.,
            through: true,
            reverse: false,
            hole: p(0., 0.),
            spacing: 1500.,
            count: 3,
            message: String::new(),
            preview: None,
            preview_error: None,
            preview_key: None,
            model: model::Model::new(),
        }
    }
}
impl Cad {
    fn push(&mut self, old: Drawing) {
        if self.undo.len() >= 60 {
            self.undo.remove(0);
        }
        self.undo.push(old);
        self.redo.clear();
    }
    fn change(&mut self, mut new: Drawing) -> Res<()> {
        if new.plane!=self.drawing.plane&&(self.drawing.version>0||!self.drawing.curves.is_empty()||!self.points.is_empty()){return Err("现有图元的工作平面已固定；新建空草图选择其他平面。");}
        enforce_fixed_points(&self.drawing, &new)?;
        validate_drawing(&mut new)?;
        // Keep shared wire endpoints attached after a driving dimension changes.
        if self.drawing.curves.len() == new.curves.len() {
            let mut moves = vec![];
            for next in &new.curves {
                let Some(prev) = self.drawing.curves.iter().find(|c| c.id == next.id) else { continue; };
                if prev.kind == next.kind && matches!(prev.kind, Line | Arc | Spline) {
                    for j in [0, prev.pts.len() - 1] {
                        if !near(prev.pts[j], next.pts[j]) {
                            moves.push((prev.pts[j], next.pts[j]));
                        }
                    }
                }
            }
            for t in &mut new.curves {
                if matches!(t.kind, Line | Arc | Spline) && t.rule == Rule::Free {
                    for j in [0, t.pts.len() - 1] {
                        if let Some((_, v)) = moves.iter().find(|(q, _)| near(*q, t.pts[j])) {
                            t.pts[j] = *v;
                        }
                    }
                }
            }
            validate_drawing(&mut new)?;
        }
        if self.drawing == new { return Ok(()); }
        let old = std::mem::replace(&mut self.drawing, new);
        self.push(old);
        self.message.clear();
        Ok(())
    }
    fn set_sketch_parameter(&mut self, name: &str, expression: &str) -> Result<(), String> {
        let mut d = self.drawing.clone();
        d.params.set(eng_core::ParameterDef {
            name: name.trim().into(), expression: expression.trim().into(), unit: "mm".into(),
            description: "草图局部参数".into(), min_value: None, max_value: None,
        }).map_err(|e| e.to_string())?;
        self.change(d).map_err(str::to_string)
    }
    fn delete_sketch_parameter(&mut self, name: &str) -> Res<()> {
        let mut d = self.drawing.clone();
        if d.params.defs.remove(name.trim()).is_none() { return Err("参数不存在"); }
        self.change(d)
    }
    fn bind_selected_dimension(&mut self, expression: &str) -> Res<()> {
        let mut d = self.drawing.clone();
        let c = d.curves.get_mut(self.selected.ok_or("请选择草图对象")?).ok_or("请选择草图对象")?;
        let expression = expression.trim();
        c.dimension_expr = if expression.is_empty() { None } else { Some(expression.into()) };
        if c.dimension_expr.is_some() { c.dim = true; }
        self.change(d)
    }
    fn history(&mut self, redo: bool) {
        let (src, dst) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(new) = src.pop() {
            dst.push(std::mem::replace(&mut self.drawing, new));
            self.selected = None;
            self.drag = None;
            self.points.clear();
            self.binding_target = None;
            self.sketch_name_draft = self.drawing.name.clone();
        }
    }
    fn start(&mut self, t: Tool) {
        if !self.editing {
            self.saved = self.drawing.clone();
            self.sketch_name_draft = self.drawing.name.clone();
            self.undo.clear();
            self.redo.clear();
            self.fit = true;
        }
        self.editing = true;
        self.op = Op::None;
        self.preview = None;
        self.preview_error = None;
        self.pending_edit = None;
        self.sketch_transform_preview = None;self.global_draft=None;
        self.tool = t;
        self.points.clear();
        self.message.clear();
        self.drag = None;
    }
    fn remove(&mut self, i: usize) {
        let mut d = self.drawing.clone();
        self.drag = None;
        let Some(curve) = d.curves.get(i) else { return; };
        if d.curves.iter().any(|c| c.reference_id == Some(curve.id) || (c.reference_id.is_none() && c.reference == Some(i))) {
            self.message = "对象仍被几何约束引用，先解除引用再删除".into();
            return;
        }
        d.curves.remove(i);
        for c in &mut d.curves {
            if c.reference_id.is_none() && c.reference.is_some_and(|k| k > i) { c.reference = c.reference.map(|k| k - 1); }
        }
        match self.change(d) {
            Ok(()) => self.selected = None,
            Err(e) => self.message = e.into(),
        }
    }
    fn append(&mut self, c: Curve) -> Res<()> {
        let mut d = self.drawing.clone();
        let i = d.curves.len();
        d.curves.push(c);
        self.change(d)?;
        self.selected = Some(i);
        Ok(())
    }
    fn project_top_face(&mut self, e: &EngineeringEntity) -> Res<()> {
        if !self.drawing.plane.is_xy(){return Err("顶面投影仅支持XY草图；不将其他平面误投影");}
        let body = inspection::verified_projection_body(e)?;
        let top = body.0.last().ok_or("实体没有可投影顶面")?;
        let z = mm(e.origin.z) + top.hi;
        let mut d = self.drawing.clone();
        if !d.curves.is_empty() && (d.z - z).abs() > 0.001 {
            return Err("顶面与当前 XY 草图标高不同；请先新建空草图或明确调整工作标高");
        }
        d.z = z;
        let frame=d.frame;
        for poly in &top.area.0 {
            for line in rings(poly) {
                d.curves.push(Curve::new(Path, line.0.iter().map(|q| frame.to_local(*q + origin(e))).collect()));
            }
        }
        if d.curves.len() == self.drawing.curves.len() {
            return Err("顶面没有有效边界");
        }
        self.change(d)?;
        self.fit = true;
        self.message = format!("已复制顶面边界至 XY 标高 {:.3}mm（静态投影，不自动追随源实体）",z);
        Ok(())
    }
    fn profile(&self) -> Res<Region> {
        region(&self.drawing.curves)
    }
    fn selected_profile(&self) -> Res<Region> {
        let r = self.profile()?;
        if let Some(i) = self.region_index {
            Ok(MultiPolygon(vec![r
                .0
                .get(i)
                .ok_or("请重新选择轮廓")?
                .clone()]))
        } else {
            Ok(r)
        }
    }
    fn operation(&self, target: Option<&EngineeringEntity>) -> Res<EngineeringEntity> {
        self.validate_feature_parameters()?;
        if !self.drawing.plane.is_xy()&&matches!(self.op,Op::Boss|Op::Revolve|Op::Sweep|Op::Loft|Op::Rib|Op::Cut){return Err("非XY草图请使用FreeCAD真实实体成形；旧水平层特征不得错误平铺");}
        if !self.drawing.frame.valid() { return Err("工作平面坐标无效"); }
        let mut e = if self.adds_body() {
            EngineeringEntity {
                id: Uuid::new_v4(),
                name: format!("轮廓拉伸 {} mm", self.depth),
                assembly_group: "Sketch-Generated".into(),
                storey: "L01".into(),
                category: EntityCategory::SketchExtrusion,
                origin: FixedPoint3D::from_mm(0, 0, 0),
                dims: ExactDimension3D::from_mm(1, 1, 1),
                cylinder: None,
                openings: vec![],
                param_bindings: Default::default(),
                classification: TagClassification::Draft,
                property_id: None,
                property_overrides: Default::default(),
                time: Default::default(),
                locked_by: None,
                color_hex: "#468ac3".into(),
            }
        } else {
            target.ok_or("请选择要编辑的实体")?.clone()
        };
        if e.locked_by.is_some() {
            return Err("构件已锁定，请先解锁");
        }
        if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){return Err("立罐专用壳体不支持通用实体特征编辑；需重新建立已核参数候选");}
        if e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){return Err("箱梁专用截面不支持通用实体特征编辑；需重新建立已核参数候选");}
        let mut body = if self.adds_body(){Body::load(&e)?}else{inspection::editable_body(&e)?};
        let depth = if matches!(self.op,Op::Cut|Op::Hole){self.cut_depth(&e,&body)?}else{self.depth};
        match self.op {
            Op::Boss => {
                let start = self.elevation
                    - if self.model.midpoint {
                        self.depth * 0.5
                    } else if self.reverse {
                        self.depth
                    } else {
                        0.
                    };
                let profile = self.drawing.frame.region_to_world(self.selected_profile()?);
                if self.model.merge {
                    let local = profile.map_coords(|q| q - origin(&e));
                    body = body.fuse(&local, start - mm(e.origin.z), self.depth)?;
                    if start < mm(e.origin.z) {
                        e.origin.z = FixedLength::from_nm((start * 1e6).round() as i128);
                    }
                } else {
                    e.origin.z = FixedLength::from_nm((start * 1e6).round() as i128);
                    body = Body::solid(profile, self.depth);
                }
            }
            Op::Revolve | Op::Loft | Op::Rib | Op::Sweep => {
                body = self.build_sections()?;
                // Section generators use local XY or a dedicated radial/height
                // convention. Move the finished horizontal layers rigidly.
                for layer in &mut body.0 { layer.area = self.drawing.frame.region_to_world(layer.area.clone()); }
                e.name = format!("{} · {:.2} mm", self.op.title(), body.height());
                e.origin.z = FixedLength::from_nm((self.drawing.z * 1e6).round() as i128);
            }
            Op::Cut => {
                let cutter = self.drawing.frame.region_to_world(self.selected_profile()?).map_coords(|q| q - origin(&e));
                body = body.directed_cut(&cutter, depth, self.reverse)?;
            }
            Op::Hole => {
                let hole = Polygon::new(
                    LineString(circle(self.hole, self.size / 2., 0., TAU, 96)),
                    vec![],
                );
                let drill = MultiPolygon(vec![hole]);
                let face = if self.reverse {
                    body.0.first()
                } else {
                    body.0.last()
                }
                .ok_or("目标缺少端面")?;
                if drill.difference(&face.area).unsigned_area() > 1e-5 {
                    return Err("孔口超出端面或与已有孔重叠");
                }
                if self.model.counterbore {
                    let d = self.model.bore_d;
                    let h = self.model.bore_h;
                    if d <= self.size || h >= depth.min(body.height()) || h <= 0. {
                        return Err("沉孔直径须大于孔径，沉孔深度须小于有效孔深");
                    }
                    let recess = MultiPolygon(vec![Polygon::new(
                        LineString(circle(self.hole, d / 2., 0., TAU, 96)),
                        vec![],
                    )]);
                    if recess.difference(&face.area).unsigned_area() > 1e-5 {
                        return Err("沉孔超出端面");
                    }
                    body = body.directed_cut(&recess, h, self.reverse)?;
                }
                body = body.directed_cut(&drill, depth, self.reverse)?;
            }
            Op::Shell => {
                if body.0.len() != 1 || self.size >= body.height() {
                    return Err("请使用单层实体，壁厚须小于高度");
                }
                let inner = body.0[0].area.buffer(-self.size);
                body = body.directed_cut(&inner, body.height() - self.size, self.reverse)?;
            }
            Op::Chamfer | Op::Fillet => {
                for l in &mut body.0 {
                    l.area = corners(&l.area, self.size, self.op == Op::Fillet)?;
                }
            }
            Op::Draft => {
                if body.0.len() != 1 || self.size >= 80. {
                    return Err("拔模需要单层实体，角度小于 80°");
                }
                let h = body.height();
                let mut layers = vec![];
                for i in 0..24 {
                    let lo = h * i as f64 / 24.;
                    let area = body.0[0].area.buffer(
                        (if self.reverse { lo } else { -lo }) * self.size.to_radians().tan(),
                    );
                    if area.0.is_empty() {
                        return Err("角度过大，顶部消失");
                    }
                    layers.push(Layer {
                        lo,
                        hi: h * (i + 1) as f64 / 24.,
                        area,
                    });
                }
                body = Body(layers);
            }
            Op::None | Op::Mirror | Op::Pattern | Op::CircularPattern | Op::RectangularPattern | Op::Split | Op::Merge | Op::Subtract | Op::Intersect => return Err("请选择特征"),
        }
        body.store(&mut e)?;
        inspection::verified_projection_body(&e)?;
        if self.adds_body() && matches!(self.op, Op::Boss | Op::Revolve | Op::Sweep | Op::Loft | Op::Rib) {
            e.property_overrides.insert("cad.source_sketch_id".into(), self.drawing.id.to_string());
            e.property_overrides.insert("cad.source_sketch_version".into(), self.drawing.version.to_string());
            e.property_overrides.insert("cad.source_sketch_name".into(), self.drawing.name.clone());
            e.property_overrides.insert("cad.source_sketch_elevation_mm".into(), self.drawing.z.to_string());
            e.property_overrides.insert("cad.source_sketch_xy_frame".into(),serde_json::to_string(&self.drawing.frame).unwrap());
            let ids: Vec<_> = self.drawing.curves.iter().filter(|c| !c.construction && !matches!(c.kind,Text|RefPoint)).map(|c| c.id).collect();
            e.property_overrides.insert("cad.source_sketch_curve_ids".into(), serde_json::to_string(&ids).unwrap());
            e.property_overrides.insert("cad.source_sketch_stale".into(), "false".into());
            if let Some(intent)=&self.drawing.nrm2_intent{e.property_overrides.insert(eng_qto::nrm2::INTENT_KEY.into(),serde_json::to_string(intent).unwrap());}
            if let Some(intent)=&self.drawing.steel_intent{if self.op!=Op::Boss{return Err("WS15 steel intent requires a straight extrusion");}e.property_overrides.insert(eng_qto::nrm2_steel::INTENT_KEY.into(),serde_json::to_string(intent).unwrap());}
        }
        Ok(e)
    }
}

fn segment_distance(q: P, a: P, b: P) -> f64 {
    let d = b - a;
    let u = q - a;
    len(u - d * ((d.x * u.x + d.y * u.y) / len(d).powi(2).max(1e-12)).clamp(0., 1.))
}
impl Cad {
    fn trim(&mut self, i: usize, q: P) -> Res<()> {
        let curve = &self.drawing.curves[i];
        if curve.kind != Line || curve.rule != Rule::Free || curve.dimension_expr.is_some()
            || self.drawing.curves.iter().any(|c| c.reference_id == Some(curve.id) || c.reference == Some(i)) {
            return Err("剪裁支持没有尺寸表达式或约束引用的自由直线");
        }
        let (a, b) = (curve.pts[0], curve.pts[1]);
        let d = b - a;
        let mut hits = vec![0., 1.];
        let cross = |a: P, b: P| a.x * b.y - a.y * b.x;
        for (j, c) in self.drawing.curves.iter().enumerate() {
            if i == j {
                continue;
            }
            for w in c.sample()?.windows(2) {
                let v = w[1] - w[0];
                let det = cross(d, v);
                if det.abs() < 1e-9 {
                    continue;
                }
                let t = cross(w[0] - a, v) / det;
                let u = cross(w[0] - a, d) / det;
                if t > 0.00001 && t < 0.99999 && (0.0..=1.).contains(&u) {
                    hits.push(t);
                }
            }
        }
        hits.sort_by(f64::total_cmp);
        hits.dedup_by(|a, b| (*a - *b).abs() < 0.00001);
        if hits.len() == 2 {
            return Err("没有相交的剪裁边界");
        }
        let u = ((q.x - a.x) * d.x + (q.y - a.y) * d.y) / len(d).powi(2);
        let j = hits.partition_point(|&t| t < u).clamp(1, hits.len() - 1);
        let mut doc = self.drawing.clone();
        let mut parts = vec![];
        if j > 1 {
            parts.push(Curve::new(Line, vec![a, a + d * hits[j - 1]]));
        }
        if j < hits.len() - 1 {
            parts.push(Curve::new(Line, vec![a + d * hits[j], b]));
        }
        if parts.is_empty() { return Err("剪裁后没有剩余线段"); }
        parts[0].id = curve.id;
        doc.curves[i] = parts.remove(0);
        doc.curves.extend(parts);
        self.change(doc)
    }
    fn place(&mut self, q: P) -> Res<()> {
        self.points.push(q);
        if self.points.len() < self.tool.count() {
            return Ok(());
        }
        let mut c = Curve::new(self.tool, self.points.clone());
        if self.tool == Circle3 {
            match arc(c.pts[0], c.pts[1], c.pts[2]) {
                Ok((center, _, _, _)) => c = Curve::new(Circle, vec![center, c.pts[0]]),
                Err(err) => { self.points.pop(); return Err(err); }
            }
        }
        c.sides = self.sides;
        c.text = self.text.clone();
        if let Err(e) = self.append(c) {
            self.points.pop();
            return Err(e);
        }
        self.points.clear();
        if self.tool == Line {
            let n = self
                .drawing
                .curves
                .iter()
                .rev()
                .take_while(|c| c.kind == Line)
                .filter(|c| near(c.pts[0], q))
                .count();
            if n == 0 {
                self.points.push(q);
            } else {
                self.tool = Pick;
            }
        } else {
            self.tool = Pick
        }
        Ok(())
    }
    fn canvas(
        &mut self,
        ui: &mut Ui,
        entity: Option<&EngineeringEntity>,
        grid_enabled: bool,
        objects: bool,
        tracking: (bool,bool),
    ) {
        let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let paint = ui.painter_at(r);
        paint.rect_filled(r, 0., Color32::from_rgb(241, 246, 251));
        let center = r.center();
        let frame=self.drawing.frame;
        // Existing context is a top projection; do not show it as a side-view.
        let entity=entity.filter(|_|self.drawing.plane.is_xy());
        let target = entity.map(|e| {
            let a = origin(e); let d=p(mm(e.dims.length),mm(e.dims.width));
            [a,a+p(d.x,0.),a+d,a+p(0.,d.y)].map(|q|frame.to_local(q))
        });
        if self.fit && r.width() > 1. && r.height() > 1. {
            let mut bounds = egui::Rect::NOTHING;
            for c in &self.drawing.curves {
                for q in c.sample().unwrap_or_default() {
                    bounds.extend_with(egui::pos2(q.x as f32, -q.y as f32));
                }
            }
            if self.transform_sketch_preview_current(){
                if let Some(v)=&self.sketch_transform_preview{for c in &v.after.curves{for q in c.sample().unwrap_or_default(){bounds.extend_with(egui::pos2(q.x as f32,-q.y as f32));}}}
            }
            if !bounds.is_finite() {
                if let Some(corners) = target {
                    for q in corners { bounds.extend_with(egui::pos2(q.x as f32,-q.y as f32)); }
                }
            }
            if bounds.is_finite() {
                self.zoom = (r.width() / bounds.width().max(100.))
                    .min(r.height() / bounds.height().max(100.))
                    * 0.72;
                self.pan = -bounds.center().to_vec2() * self.zoom;
            }
            self.fit = false;
        }
        if resp.dragged_by(egui::PointerButton::Middle) {
            self.pan += resp.drag_delta();
        }
        if let Some(mouse) = resp.hover_pos() {
            let s = ui.input(|i| i.raw_scroll_delta.y);
            if s != 0. {
                let z = (self.zoom * (s * 0.0025).exp()).clamp(0.0001, 1000.);
                self.pan = mouse - center - (mouse - center - self.pan) * (z / self.zoom);
                self.zoom = z;
            }
        }
        let zero = center + self.pan;
        let z = self.zoom;
        let sc = |q: P| zero + egui::vec2(q.x as f32, -q.y as f32) * z;
        let grid = 10_f32.powf((20. / z).log10().ceil());
        for axis in 0..2 {
            let base = zero[axis];
            let step = grid * z;
            let first = ((r.min[axis] - base) / step).ceil() as i32;
            for k in first..first + ((r.size()[axis] / step) as i32 + 1) {
                let mut a = r.min;
                let mut b = r.max;
                a[axis] = base + k as f32 * step;
                b[axis] = a[axis];
                paint.line_segment(
                    [a, b],
                    Stroke::new(
                        1.0_f32,
                        if k == 0 {
                            Color32::from_rgb(132, 161, 182)
                        } else {
                            Color32::from_rgb(224, 233, 242)
                        },
                    ),
                );
            }
        }
        if let Some(e) = entity {
            if let Ok(body) = Body::load(e) {
                for poly in &body.0.last().unwrap().area.0 {
                    for line in rings(poly) {
                        paint.add(egui::Shape::line(
                            line.0.iter().map(|q| sc(frame.to_local(*q + origin(e)))).collect(),
                            Stroke::new(2.0_f32, Color32::from_rgb(167, 178, 188)),
                        ));
                    }
                }
            }
        }
        if let Ok(area) = self.profile() {
            for poly in &area.0 {
                for t in poly.earcut_triangles_iter() {
                    paint.add(egui::Shape::convex_polygon(
                        t.to_array().map(sc).to_vec(),
                        Color32::from_rgb(198, 226, 248),
                        Stroke::NONE,
                    ));
                }
            }
        }
        if self.transform_sketch_preview_current(){
            if let Some(v)=&self.sketch_transform_preview {
                for c in &v.after.curves {
                    if v.before.curves.iter().any(|old|old==c){continue;}
                    if let Ok(path)=c.sample(){if path.len()>1{
                        paint.add(egui::Shape::line(path.into_iter().map(sc).collect(),Stroke::new(2.5_f32,Color32::from_rgb(12,155,97))));
                    }}
                }
            }
        }
        if let Some(candidate)=self.global_draft.as_ref().and_then(|d|d.preview.as_ref()){for curve in &candidate.curves{if let Ok(path)=curve.sample(){paint.add(egui::Shape::line(path.into_iter().map(sc).collect(),Stroke::new(2.5_f32,Color32::from_rgb(12,155,97))));}}}
        let cursor = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        let raw = cursor
            .map(|mouse| {
                p(
                    ((mouse.x - zero.x) / z) as f64,
                    ((zero.y - mouse.y) / z) as f64,
                )
            })
            .unwrap_or_default();
        let mut q = if grid_enabled && self.snap > 0. {
            p(
                (raw.x / self.snap).round() * self.snap,
                (raw.y / self.snap).round() * self.snap,
            )
        } else {
            raw
        };
        let mut nearest = None;
        let mut dist = 9. / z as f64;
        let mut handle = None;
        let mut landmark = None;
        let mut snap = if objects { 9. / z as f64 } else { 0. };
        for (i, c) in self.drawing.curves.iter().enumerate() {
            let path = c.sample().unwrap_or_default();
            let col = if self.selected == Some(i) {
                Color32::from_rgb(222, 108, 16)
            } else if c.construction {
                SW_MUTED
            } else if c.rule != Rule::Free {
                Color32::from_rgb(12, 122, 89)
            } else {
                SW_BLUE
            };
            if c.kind == RefPoint {
                let a=sc(c.pts[0]);
                paint.line_segment([a-egui::vec2(6.,0.),a+egui::vec2(6.,0.)],Stroke::new(1.5_f32,col));
                paint.line_segment([a-egui::vec2(0.,6.),a+egui::vec2(0.,6.)],Stroke::new(1.5_f32,col));
                let d=len(raw-c.pts[0]);if d<dist{dist=d;nearest=Some(i);}
            }
            if c.kind == Text {
                paint.text(
                    sc(c.pts[0]),
                    egui::Align2::LEFT_CENTER,
                    &c.text,
                    egui::FontId::proportional(14.),
                    col,
                );
            }
            for w in path.windows(2) {
                let d = segment_distance(raw, w[0], w[1]);
                if d < dist {
                    dist = d;
                    nearest = Some(i);
                }
            }
            if path.len() > 1 {
                paint.add(egui::Shape::line(
                    path.iter().copied().map(sc).collect(),
                    Stroke::new(1.8_f32, col),
                ));
            }
            for (j, &pt) in c.pts.iter().enumerate() {
                if c.kind != Path || self.selected == Some(i) {
                    paint.circle_filled(sc(pt), 3., col);
                }
                let d = len(raw - pt);
                if d < snap && self.drag != Some((i, j)) {
                    snap = d;
                    q = pt;
                    handle = Some((i, j));
                    landmark = None;
                    nearest = Some(i);
                }
            }
            if objects
                && (self.drag.is_some() || !matches!(self.tool, Pick | Trim | Dim))
                && self.drag.map(|(index, _)| index) != Some(i)
            {
                c.landmarks(&path, |point, label| {
                    let distance = len(raw - point);
                    if distance < snap {
                        snap = distance;
                        q = point;
                        landmark = Some(label);
                        handle = None;
                    }
                });
            }
            let global_driving=self.drawing.global_constraints.as_ref().is_some_and(|g|g.driving(c.id));
            if (c.dim||global_driving) && c.pts.len() > 1 {
                let a = sc(c.pts[0]);
                let b = sc(c.pts[1]);
                let offset = egui::vec2(0., -23.);
                let pen = Stroke::new(1.0_f32, SW_TEXT);
                let (b, label) = match c.kind {
                    Circle | Circle3 => (b, format!("Ø {:.2}", c.measure())),
                    Ellipse => (b, format!("A {:.2} × B {:.2}", c.measure(), len(c.pts[2] - c.pts[0]) * 2.)),
                    ArcSlot => (b, format!("R {:.2} · W {:.2}", c.measure(), len(c.pts[3] - c.pts[2]) * 2.)),
                    Arc => (b, format!("R {:.2}", c.measure())),
                    Rect | Center => (
                        egui::pos2(b.x, a.y),
                        format!(
                            "{:.2} × {:.2}",
                            c.measure(),
                            (c.pts[1].y - c.pts[0].y).abs()
                                * if c.kind == Center { 2. } else { 1. }
                        ),
                    ),
                    _ => (b, format!("{:.2} mm", c.measure())),
                };
                for x in [a, b] {
                    paint.line_segment([x, x + offset], pen);
                }
                paint.line_segment([a + offset, b + offset], pen);
                paint.text(
                    a + (b - a) * 0.5 + offset,
                    egui::Align2::CENTER_BOTTOM,
                    if global_driving{format!("G · {label}")}else{label},
                    egui::FontId::proportional(12.),
                    SW_TEXT,
                );
            }
        }
        if self.tool == Line && handle.is_none() && landmark.is_none() {
            if let Some(&start) = self.points.last() {
                q = track_line(start, q, tracking);
            }
        }
        if cursor.is_some() {
            if self.tool != Pick {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if let Some(label) = landmark {
                paint.text(
                    sc(q) + egui::vec2(10., -10.),
                    egui::Align2::LEFT_BOTTOM,
                    crate::localize::tr(ui.ctx(),label),
                    egui::FontId::proportional(13.),
                    SW_OK,
                );
            }
            if handle.is_some() || landmark.is_some() {
                paint.circle_stroke(sc(q), 6., Stroke::new(1.6_f32, SW_OK));
            }
            if !self.points.is_empty() {
                let mut pts = self.points.clone();
                pts.push(q);
                let preview = if pts.len() == self.tool.count() {
                    let mut c = Curve::new(self.tool, pts);
                    c.sides = self.sides;
                    c.sample().unwrap_or_default()
                } else {
                    pts
                };
                paint.add(egui::Shape::line(
                    preview.into_iter().map(sc).collect(),
                    Stroke::new(1.6_f32, SW_BLUE),
                ));
                let a = self.points[0];
                paint.text(
                    sc(q) + egui::vec2(10., 10.),
                    egui::Align2::LEFT_TOP,
                    format!("{:.2} mm", len(q - a)),
                    egui::FontId::proportional(12.),
                    SW_TEXT,
                );
            }
        }
        if self.global_draft.is_some(){if !ui.ctx().wants_keyboard_input()&&ui.input(|i|i.key_pressed(egui::Key::Escape)){self.global_draft=None;self.message="已取消全局约束候选；原草图不变".into();}return;}
        if self.drawing.global_constraints.is_some()&&self.tool==Pick&&resp.drag_started_by(egui::PointerButton::Primary){self.message="全局约束草图须通过全局工具修改驱动项，不直接拖点破坏求解证据".into();return;}
        if self.tool == Pick && resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(start) = ui.input(|i| i.pointer.press_origin()) {
                for (i, c) in self.drawing.curves.iter().enumerate() {
                    if c.rule != Rule::Fixed {
                        for (j, v) in c.pts.iter().enumerate() {
                            if sc(*v).distance(start) < 9. {
                                self.drag = Some((i, j));
                            }
                        }
                    }
                }
                if let Some((i, _)) = self.drag {
                    self.push(self.drawing.clone());
                    self.selected = Some(i);
                }
            }
        }
        if resp.drag_stopped() {
            self.drag = None
        }
        if let Some((i, j)) = self.drag.filter(|(i, _)| *i < self.drawing.curves.len()) {
            let mut d = self.drawing.clone();
            let old = d.curves[i].pts[j];
            let point_only=d.curves[i].kind==RefPoint;
            for t in &mut d.curves {
                if !point_only && matches!(t.kind, Line | Arc | Spline | Path) && t.rule == Rule::Free {
                    for v in &mut t.pts {
                        if near(*v, old) {
                            *v = q;
                        }
                    }
                }
            }
            d.curves[i].pts[j] = q;
            if validate_drawing(&mut d).is_ok() {
                self.drawing = d;
            }
        }
        if resp.clicked() {
            let result = match self.tool {
                Pick => {
                    self.selected = nearest;
                    Ok(())
                }
                Dim => {
                    self.selected = nearest;
                    if let Some(i) = nearest {
                        if matches!(self.drawing.curves[i].kind,Text|RefPoint) {
                            self.message = "文字或参考点没有可标注长度；在控制点坐标编辑位置".into();
                            return;
                        }
                        let mut d = self.drawing.clone();
                        d.curves[i].dim = true;
                        self.change(d)
                    } else {
                        Err("请选择一条曲线")
                    }
                }
                Trim => nearest.ok_or("请选择直线").and_then(|i| self.trim(i, raw)),
                _ => self.place(q),
            };
            if let Err(msg) = result {
                self.message = msg.into()
            }
        }
        if !ui.ctx().wants_keyboard_input() {
            if resp.secondary_clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pending_edit = None;
                self.sketch_transform_preview=None;
                self.points.clear();
                self.tool = Pick;
                self.drag = None;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                if let Some(i) = self.selected {
                    self.remove(i)
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::F)) {
                self.fit = true;
            }
            if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
                self.history(ui.input(|i| i.modifiers.shift));
            }
            if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Y)) {
                self.history(true);
            }
            for (key, t) in [
                (egui::Key::L, Line),
                (egui::Key::R, Rect),
                (egui::Key::C, Circle),
                (egui::Key::A, Arc),
                (egui::Key::D, Dim),
            ] {
                if ui.input(|i| !i.modifiers.command && i.key_pressed(key)) {
                    if self.sketch_transform_preview.is_none(){self.start(t);}else{self.message="请先确认或取消草图变换候选".into();}
                }
            }
        }
        paint.text(
            r.left_top() + egui::vec2(12., 10.),
            egui::Align2::LEFT_TOP,
            if self.drawing.global_constraints.is_some(){format!("{} · {}",self.drawing.plane.code(),crate::localize::tr(ui.ctx(),"全局约束草图 · 使用FreeCAD全局约束工具编辑驱动项，保护直接几何编辑"))}else{format!("{}  {}={:.2} mm  ·  {}  ·  {}",self.drawing.plane.code(),self.drawing.plane.offset_axis(),self.drawing.z,crate::localize::tr(ui.ctx(),self.tool.title()),crate::localize::tr(ui.ctx(),self.tool.hint()))},
            egui::FontId::proportional(13.),
            SW_TEXT,
        );
        paint.text(
            r.left_bottom() + egui::vec2(12., -10.),
            egui::Align2::LEFT_BOTTOM,
            {let [x,y,z]=self.drawing.plane.world(frame.to_world(q),self.drawing.z);format!("U {:.2} V {:.2}  /  XYZ ({:.2}, {:.2}, {:.2}) mm · {} {}mm",q.x,q.y,x,y,z,crate::localize::tr(ui.ctx(),"网格"),grid)},
            egui::FontId::proportional(12.),
            SW_MUTED,
        );
    }
}

fn number(ui: &mut Ui, label: &str, n: &mut f64, min: f64) -> bool {
    ui.horizontal(|ui| {
        ui.label(crate::localize::tr(ui.ctx(),label));
        ui.add(
            egui::DragValue::new(n)
                .speed(0.5)
                .max_decimals(3)
                .range(min..=1e7),
        )
        .changed()
    })
    .inner
}
impl Cad {
    pub(super) fn restore(&mut self, doc: &ProjectDocument) {
        *self = Self::default();
        let load = |value: &serde_json::Value| -> Result<(Drawing, bool), String> {
            let original: Drawing = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            let mut normalized = original.clone();
            validate_drawing(&mut normalized).map_err(str::to_string)?;
            // Coordinates can move by roundoff during an idempotent solve (e.g.
            // rotated ellipse). Do not turn harmless floating-point noise into
            // a false migration or a corrupt-archive error.
            let mut comparable = original.clone();
            for (old, new) in comparable.curves.iter_mut().zip(&normalized.curves) {
                if old.pts.len() == new.pts.len() && old.pts.iter().zip(&new.pts).all(|(a,b)| len(*a-*b) <= 1e-8) {
                    old.pts = new.pts.clone();
                }
            }
            let changed = normalized != comparable;
            Ok((if changed { normalized } else { original }, changed))
        };
        let loaded = (|| -> Result<(), String> {
            if doc.cad_sketch.is_null() {
                if !doc.cad_sketch_archive.is_empty() { return Err("草图库缺少当前已应用草图".into()); }
                return Ok(());
            }
            let (active, changed) = load(&doc.cad_sketch)?;
            let mut ids = std::collections::HashSet::from([active.id]);
            let mut curve_ids: std::collections::HashSet<_> = active.curves.iter().map(|c|c.id).collect();
            if doc.cad_sketch_archive.len() > 255 { return Err("草图库超过256个草图的当前上限".into()); }
            let mut archive = Vec::new();
            for raw in &doc.cad_sketch_archive {
                let (sketch, normalized) = load(raw)?;
                if normalized || !ids.insert(sketch.id) || sketch.curves.iter().any(|c| !curve_ids.insert(c.id)) {
                    return Err("归档草图身份或数据不一致；禁止覆盖已有工程".into());
                }
                archive.push(sketch);
            }
            self.drawing = active.clone(); self.saved = active;
            self.archive = archive;
            self.needs_id_migration = changed;
            Ok(())
        })();
        if let Err(e) = loaded { self.storage_error = Some(e.clone()); self.message = e; }
    }
    pub(super) fn from_recovery(doc: &ProjectDocument, value: serde_json::Value) -> Result<Self, String> {
        let mut restored = Self::default();
        restored.restore(doc);
        if let Some(e) = &restored.storage_error { return Err(e.clone()); }
        let mut draft: Drawing = serde_json::from_value(value).map_err(|e| e.to_string())?;
        validate_drawing(&mut draft).map_err(str::to_string)?;
        // Old single-sketch projects had no sketch id. They could only edit
        // the active sketch until explicit migration, so adopt its recovery id
        // when the recovered version matches the legacy applied version.
        if !doc.cad_sketch.is_null() && doc.cad_sketch.get("id").and_then(|v|v.as_str()).and_then(|v|Uuid::parse_str(v).ok()).is_none_or(|id|id.is_nil()) && draft.version == restored.drawing.version {
            restored.drawing.id = draft.id;
            restored.saved.id = draft.id;
        }
        // A recovery draft belongs to the applied active sketch or is one new
        // unapplied sketch. It may never silently replace a different archive.
        if restored.archive.iter().any(|d| d.id == draft.id || d.curves.iter().any(|c|draft.curves.iter().any(|v|v.id == c.id)))
            || (draft.id != restored.drawing.id && restored.drawing.curves.iter().any(|c|draft.curves.iter().any(|v|v.id == c.id)))
            || (!doc.cad_sketch.is_null() && draft.id == restored.drawing.id && draft.version != restored.drawing.version)
            || (draft.id != restored.drawing.id && !doc.cad_sketch.is_null() && draft.version != 0) {
            return Err("恢复草稿与已应用草图身份或版本不一致".into());
        }
        restored.start(Pick);
        restored.drawing = draft;
        restored.sketch_name_draft = restored.drawing.name.clone();
        restored.fit = true;
        Ok(restored)
    }
    fn finish(&mut self, doc: &mut ProjectDocument) {
        // A new sketch is a separate document object. Preserve the old applied
        // active object, not its temporary edits, before committing the new one.
        if self.editing && !doc.cad_sketch.is_null() && self.drawing.id != self.saved.id {
            self.archive.push(self.saved.clone());
        }
        self.drawing.version = self.drawing.version.saturating_add(1);
        self.write_sketch(doc);
        self.needs_id_migration = false;
        self.editing = false;
        self.selected = None;
        self.points.clear();
        self.drag = None;
    }
    fn write_sketch(&self, doc: &mut ProjectDocument) {
        doc.cad_sketch = serde_json::to_value(&self.drawing).unwrap();
        doc.cad_sketch_archive = self.archive.iter().map(|d| serde_json::to_value(d).unwrap()).collect();
        doc.sketches.retain(|s| !["profile-xy-","profile-xz-","profile-yz-"].iter().any(|prefix|s.id.starts_with(prefix)));
        let mut all: Vec<_> = self.archive.iter().chain(std::iter::once(&self.drawing)).collect();
        all.sort_by_key(|s| s.id);
        for drawing in all {
            for (i, c) in drawing.curves.iter().enumerate() {
                if c.construction || matches!(c.kind,Text|RefPoint) { continue; }
                if let Ok(mut pts) = c.sample() {
                    let closed = near(pts[0], *pts.last().unwrap());
                    if closed { pts.pop(); }
                    doc.sketches.push(Sketch2D {
                        id: format!("profile-{}-{}-{}", drawing.plane.code().to_ascii_lowercase(),drawing.id, c.id),
                        name: format!("{} / {} {}", drawing.name, c.kind.title(), i + 1),
                        plane: drawing.plane.code().into(),
                        elevation: FixedLength::from_nm((drawing.z * 1e6).round() as i128),
                        points: pts.iter().map(|q| {
                            let world=drawing.frame.to_world(*q);
                            eng_core::sketch::SketchPoint2D {
                                x: FixedLength::from_nm((world.x * 1e6).round() as i128),
                                y: FixedLength::from_nm((world.y * 1e6).round() as i128),
                            }
                        }).collect(),
                        closed,
                        constraints: vec![],
                    });
                }
            }
        }
    }
    fn transform_sketch_candidate(&self,name:&'static str)->Res<SketchTransformPreview>{
        if is_sketch_pair_edit(name){return self.line_pair_candidate(name);}
        if is_sketch_group_edit(name){return self.group_transform_candidate(name);}
        let i=self.selected.ok_or("请选择独立草图图元")?;
        let source=self.drawing.curves.get(i).ok_or("请选择独立草图图元")?;
        if !matches!(source.kind,Line|Rect|Center|Circle|Circle3|Ellipse|Arc|Slot|ArcSlot|Poly|Spline|Path)
            || source.rule!=Rule::Free || source.reference_id.is_some() || source.reference.is_some() ||
            source.dimension_expr.is_some() || source.dim {
            return Err("仅支持自由且无尺寸绑定的独立草图图元");
        }
        let source_path=source.sample()?;
        if source_path.len()>4096 || self.drawing.curves.len()>2048{return Err("变换图元或草图数量超出本批范围");}
        if self.drawing.curves.iter().enumerate().any(|(j,other)|j!=i &&
            (other.reference_id==Some(source.id) || other.reference==Some(i) ||
             other.pts.iter().any(|q|source.pts.iter().any(|v|near(*q,*v))))) {
            return Err("图元仍连接或被引用；解除关联后再变换");
        }
        let input=self.sketch_transform.clone();
        let translate=matches!(name,"移动草图对象"|"复制草图对象");
        let copy=matches!(name,"复制草图对象"|"草图圆周阵列");
        let valid_point=|q:P|q.x.is_finite()&&q.y.is_finite()&&q.x.abs()<=1e7&&q.y.abs()<=1e7;
        if translate {
            if !valid_point(input.delta)||len(input.delta)<=0.001{return Err("请输入非零且有限的平移量");}
        }else if !valid_point(input.pivot)||!input.angle_deg.is_finite()||
            input.angle_deg.abs()<=0.001||input.angle_deg.abs()>=360.{
            return Err("旋转中心及非零旋转角必须有效，角度绝对值小于360°");
        }
        let count=if name=="草图圆周阵列"{
            if !(2..=32).contains(&input.count){return Err("圆周阵列总数须在2至32之间");}
            if input.angle_deg.abs()*(input.count-1) as f64>=360.-1e-8{return Err("圆周阵列总扫角必须小于360°，避免重复");}
            input.count
        }else{2};
        let mut d=self.drawing.clone();
        let same_path=|a:&[P],b:&[P]|a.len()==b.len()&&a.iter().all(|q|b.iter().any(|v|near(*q,*v)));
        // A circle rotated about its own centre has unchanged geometry, regardless of polygon sample phase.
        let circle_center=match source.kind{Circle=>Some(source.pts[0]),Circle3=>Some(arc(source.pts[0],source.pts[1],source.pts[2])?.0),_=>None};
        if !translate&&circle_center.is_some_and(|q|near(q,input.pivot)){return Err("圆心自身旋转不会改变圆形几何");}
        for k in 1..count{
            let transform=|q:P|if translate{q+input.delta}else{
                let rad=input.angle_deg.to_radians()*k as f64;
                let (sn,cs)=rad.sin_cos(); let v=q-input.pivot;
                input.pivot+p(v.x*cs-v.y*sn,v.x*sn+v.y*cs)
            };
            let mut c=source.clone();
            if !translate&&matches!(c.kind,Rect|Center){
                // Axis-aligned rectangle constructors cannot store rotated rectangles.
                // Keep its actual four transformed corners as an explicit closed path.
                c.kind=Path;c.pts=source_path.iter().copied().map(transform).collect();
            }else{c.pts.iter_mut().for_each(|q|*q=transform(*q));}
            if c.pts.iter().any(|q|!valid_point(*q)){return Err("变换后的图元超出工作范围");}
            let path=c.sample()?;
            if !translate&&same_path(&path,&source_path){return Err("变换不会改变图元轮廓");}
            for (j,other) in d.curves.iter().enumerate(){
                if j==i&&!copy{continue;}
                let other_path=other.sample()?;
                if same_path(&path,&other_path) ||
                    (!c.construction&&!other.construction && c.pts.iter().any(|q|other.pts.iter().any(|v|near(*q,*v)))) {
                    return Err("变换与现有图元重复或形成未审定的控制点连接");
                }
            }
            if copy{c.id=Uuid::new_v4();d.curves.push(c);}
            else{d.curves[i]=c;}
        }
        // Open sketches remain usable; if formed into a body the existing closed-region
        // validator still independently rejects crossing or invalid outlines.
        enforce_fixed_points(&self.drawing,&d)?;validate_drawing(&mut d)?;
        Ok(SketchTransformPreview{name,selection:i,input,before:self.drawing.clone(),after:d})
    }
    fn transform_sketch_preview_current(&self)->bool{
        self.sketch_transform_preview.as_ref().is_some_and(|v|self.pending_edit==Some(v.name)&&
            self.selected==Some(v.selection)&&self.sketch_transform==v.input&&self.drawing==v.before)
    }
    fn confirm_sketch_transform(&mut self)->Res<()>{
        if !self.transform_sketch_preview_current(){return Err("草图或变换参数已改变，请重新预览");}
        let v=self.sketch_transform_preview.as_ref().unwrap().clone();
        // Candidate was validated above; the ordinary change() may propagate shared
        // wire endpoints and would be wrong for rigid independent transforms.
        enforce_fixed_points(&self.drawing,&v.after)?;
        let mut next=v.after;validate_drawing(&mut next)?;
        let old=std::mem::replace(&mut self.drawing,next);self.push(old);
        self.sketch_transform_preview=None;self.pending_edit=None;self.fit=true;
        self.message="草图变换已确认，尚未应用草图版本".into();Ok(())
    }
    fn modify(&mut self, what: &str) -> Res<()> {
        let i = self.selected.ok_or("请先在画布或列表中选择对象")?;
        let mut d = self.drawing.clone();
        let c = d.curves.get(i).ok_or("请重新选择对象")?.clone();
        if c.kind == RefPoint { return Err("参考点只支持坐标调整、固定、删除或捕捉，不支持轮廓修改"); }
        match what {
            "延伸实体" | "分割实体" => {
                if c.kind != Line || c.rule != Rule::Free || c.dim || c.reference.is_some() || c.dimension_expr.is_some()
                    || d.curves.iter().any(|other| other.reference == Some(i))
                {
                    return Err("仅支持未标注、未被约束引用的自由直线；请先解除相关约束");
                }
                let a = c.pts[0];
                let b = c.pts[1];
                let length = len(b - a);
                if !self.size.is_finite() || self.size <= 0.001 || length <= 0.001 {
                    return Err("请输入有效的正距离");
                }
                let direction = unit(b - a);
                if what == "延伸实体" {
                    // Do not silently relocate connected geometry or its constraints.
                    let endpoint = if self.reverse { a } else { b };
                    if d.curves.iter().enumerate().any(|(j, other)| {
                        j != i && other.pts.iter().any(|point| near(*point, endpoint))
                    }) {
                        return Err("待延伸端点与其他对象连接；请先解除连接或选择另一端");
                    }
                    if self.reverse {
                        d.curves[i].pts[0] = a - direction * self.size;
                    } else {
                        d.curves[i].pts[1] = b + direction * self.size;
                    }
                } else {
                    if self.size >= length - 0.001 {
                        return Err("分割距离须小于直线长度");
                    }
                    let split = a + direction * self.size;
                    let mut second = c.clone();
                    second.id = Uuid::new_v4();
                    second.pts[0] = split;
                    d.curves[i].pts[1] = split;
                    d.curves.push(second);
                }
            }
            "镜像实体" | "草图阵列" => {
                let count = if what == "镜像实体" {
                    2
                } else {
                    self.count
                };
                for k in 1..count {
                    let mut copy = c.clone();
                    copy.id = Uuid::new_v4();
                    copy.reference_id = None;
                    copy.rule = Rule::Free;
                    copy.reference = None;
                    for v in &mut copy.pts {
                        if what == "镜像实体" {
                            if self.axis_y {
                                v.y = -v.y
                            } else {
                                v.x = -v.x
                            }
                        } else {
                            if self.axis_y {
                                v.y += k as f64 * self.spacing
                            } else {
                                v.x += k as f64 * self.spacing
                            }
                        }
                    }
                    d.curves.push(copy);
                }
            }
            "等距实体" | "草图圆角" | "草图倒角" => {
                if c.dimension_expr.is_some() { return Err("先解除尺寸表达式再修改轮廓"); }
                if c.rule == Rule::Fixed && what != "等距实体" {
                    return Err("请先解除固定约束");
                }
                if what == "等距实体" && matches!(c.kind, Line | Circle | Arc) {
                    let mut copy = c.clone();
                    copy.id = Uuid::new_v4();
                    copy.reference_id = None;
                    copy.rule = Rule::Free;
                    copy.reference = None;
                    let delta = if self.reverse { -self.size } else { self.size };
                    let a = c.pts[0];
                    let b = c.pts[1];
                    if c.kind == Line {
                        let shift = rot(unit(b - a)) * delta;
                        for v in &mut copy.pts {
                            *v = *v + shift;
                        }
                    } else {
                        let center = if c.kind == Circle {
                            a
                        } else {
                            arc(a, b, c.pts[2])?.0
                        };
                        let first = if c.kind == Circle { 1 } else { 0 };
                        if len(b - center) + delta <= 0.001 {
                            return Err("向内距离必须小于半径");
                        }
                        for v in &mut copy.pts[first..] {
                            *v = *v + unit(*v - center) * delta;
                        }
                    }
                    d.curves.push(copy);
                    return self.change(d);
                }
                if matches!(c.kind, Circle | Arc) {
                    return Err("请选择带直边的闭合轮廓");
                }
                let area = region(std::slice::from_ref(&c))?;
                let result = if what == "等距实体" {
                    area.buffer(if self.reverse { -self.size } else { self.size })
                } else {
                    corners(&area, self.size, what == "草图圆角")?
                };
                if result.0.len() > 1 {
                    return Err("等距后分为多个区域，请减小距离");
                }
                let poly = result.0.first().ok_or("尺寸过大")?;
                let mut path = Curve::new(Path, poly.exterior().0.clone());
                if what == "等距实体" {
                    d.curves.push(path)
                } else {
                    path.id = c.id;
                    d.curves[i] = path;
                }
            }
            _ => return Err("请选择编辑操作"),
        }
        self.change(d)
    }
    #[cfg(test)]
    fn properties(&mut self,ui:&mut Ui){self.properties_section(ui,None);}
    fn properties_section(&mut self, ui: &mut Ui,page:Option<usize>) {
        if page.is_none(){ui.heading(format!("{} · {}",self.drawing.plane.code(),crate::localize::tr(ui.ctx(),"草图")));}
        if page.is_none_or(|p|p==1){if let Some(name) = self.pending_edit {
            ui.strong(crate::localize::tr(ui.ctx(),name));
            ui.label(
                crate::localize::tr_message(ui.ctx(),self.selected
                    .map_or("单击画布或下方列表选择对象".into(), |i| {
                        format!("目标 · 对象 {}", i + 1)
                    })),
            );
            if is_sketch_transform(name) {
                if is_sketch_group_edit(name){
                    ui.label(crate::localize::tr(ui.ctx(),"勾选完整图元集合"));
                    egui::ScrollArea::vertical().id_salt("r18c_members").max_height(155.).show(ui,|ui|{
                        for (i,c) in self.drawing.curves.iter().enumerate(){
                            let mut checked=self.sketch_transform.members.contains(&c.id);
                            let label=format!("{} {} · {}",crate::localize::tr(ui.ctx(),c.kind.title()),i+1,&c.id.to_string()[..8]);
                            if ui.checkbox(&mut checked,label).changed(){
                                if checked{self.sketch_transform.members.push(c.id);self.sketch_transform.members.sort();}
                                else{self.sketch_transform.members.retain(|id|*id!=c.id);}
                                self.selected=self.drawing.curves.iter().position(|q|self.sketch_transform.members.contains(&q.id));
                            }
                        }
                    });
                    ui.label(format!("{}",self.sketch_transform.members.len()));
                    if name=="任意直线镜像"{
                        number(ui,"镜像轴 A X mm",&mut self.sketch_transform.mirror_a.x,-1e7);
                        number(ui,"镜像轴 A Y mm",&mut self.sketch_transform.mirror_a.y,-1e7);
                        number(ui,"镜像轴 B X mm",&mut self.sketch_transform.mirror_b.x,-1e7);
                        number(ui,"镜像轴 B Y mm",&mut self.sketch_transform.mirror_b.y,-1e7);
                    }else{
                        number(ui,if name=="矩形草图阵列"{"列间距 X mm"}else{"局部 ΔX mm"},&mut self.sketch_transform.delta.x,-1e7);
                        number(ui,if name=="矩形草图阵列"{"行间距 Y mm"}else{"局部 ΔY mm"},&mut self.sketch_transform.delta.y,-1e7);
                        if name=="矩形草图阵列"{
                            ui.add(egui::Slider::new(&mut self.sketch_transform.rows,1..=16).text(crate::localize::tr(ui.ctx(),"行数")));
                            ui.add(egui::Slider::new(&mut self.sketch_transform.columns,1..=16).text(crate::localize::tr(ui.ctx(),"列数")));
                        }
                    }
                    ui.small(crate::localize::tr(ui.ctx(),"集合内部连接保留；外部连接须先处理"));
                }else if is_sketch_pair_edit(name){
                    let label=self.drawing.curves.iter().position(|c|Some(c.id)==self.sketch_transform.other)
                        .map_or(crate::localize::tr(ui.ctx(),"选择第二直线").to_owned(),|i|format!("{} {} · {}",crate::localize::tr(ui.ctx(),"直线"),i+1,&self.drawing.curves[i].id.to_string()[..8]));
                    egui::ComboBox::from_id_salt("r18b_pair_line").selected_text(label).show_ui(ui,|ui|{
                        for (i,c) in self.drawing.curves.iter().enumerate(){
                            if c.kind==Line&&Some(i)!=self.selected{
                                ui.selectable_value(&mut self.sketch_transform.other,Some(c.id),format!("{} {} · {}",crate::localize::tr(ui.ctx(),"直线"),i+1,&c.id.to_string()[..8]));
                            }
                        }
                    });
                    if matches!(name,"两线圆角"|"两线倒角"){
                        number(ui,if name=="两线圆角"{"圆角半径 mm"}else{"双边等退距 mm"},&mut self.sketch_transform.corner_size,0.001);
                    }else{
                        ui.checkbox(&mut self.sketch_transform.start_endpoint,crate::localize::tr(ui.ctx(),"修改起点（默认终点）"));
                    }
                    ui.small(crate::localize::tr(ui.ctx(),"第一直线为主选，第二直线以UUID绑定"));
                }else if matches!(name,"移动草图对象"|"复制草图对象"){
                    number(ui,"局部 ΔX mm",&mut self.sketch_transform.delta.x,-1e7);
                    number(ui,"局部 ΔY mm",&mut self.sketch_transform.delta.y,-1e7);
                }else{
                    number(ui,"旋转中心 X mm",&mut self.sketch_transform.pivot.x,-1e7);
                    number(ui,"旋转中心 Y mm",&mut self.sketch_transform.pivot.y,-1e7);
                    ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"旋转步进角°（逆时针为正）"));
                        ui.add(egui::DragValue::new(&mut self.sketch_transform.angle_deg).range(-359.999..=359.999).max_decimals(3));});
                    if name=="草图圆周阵列"{ui.add(egui::Slider::new(&mut self.sketch_transform.count,2..=32).text(crate::localize::tr(ui.ctx(),"总数")));}
                }
                if !is_sketch_pair_edit(name)&&!is_sketch_group_edit(name){ui.small(crate::localize::tr(ui.ctx(),"局部XY坐标 · 独立图元 · 新副本独立身份"));}
                let ready=self.selected.is_some()&&(!is_sketch_pair_edit(name)||self.sketch_transform.other.is_some())&&(!is_sketch_group_edit(name)||!self.sketch_transform.members.is_empty());
                if crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览草图变换",ready,false).clicked(){
                    match self.transform_sketch_candidate(name){
                        Ok(v)=>{self.sketch_transform_preview=Some(v);self.message.clear();self.fit=true;}
                        Err(e)=>{self.message=e.into();}
                    }
                }
                let current=self.transform_sketch_preview_current();
                if let Some(v)=&self.sketch_transform_preview {
                    ui.label(crate::localize::tr(ui.ctx(),if current{"绿色轮廓为待确认候选，原草图未改变"}else{"候选已失效，请重新预览"}));
                    ui.label(format!("{} → {}",v.before.curves.len(),v.after.curves.len()));
                }
                ui.horizontal(|ui|{
                    if crate::icons::action_button(ui,SwIcon::CheckOk,"确认草图变换",current,false).clicked(){
                        if let Err(e)=self.confirm_sketch_transform(){self.message=e.into();}
                    }
                    if crate::icons::action_button(ui,SwIcon::ClearX,"取消草图变换",true,false).clicked(){
                        self.sketch_transform_preview=None;self.pending_edit=None;self.message.clear();self.fit=true;
                    }
                });
            } else {
            match name {
                "镜像实体" => {
                    ui.checkbox(&mut self.axis_y, crate::localize::tr(ui.ctx(),"关于 X 轴镜像（默认 Y 轴）"));
                }
                "延伸实体" => {
                    number(ui, "延伸距离 mm", &mut self.size, 0.001);
                    ui.checkbox(&mut self.reverse, crate::localize::tr(ui.ctx(),"延伸起点（默认终点）"));
                }
                "分割实体" => {
                    number(ui, "距起点 mm", &mut self.size, 0.001);
                }
                "草图阵列" => {
                    ui.checkbox(&mut self.axis_y, crate::localize::tr(ui.ctx(),"沿 Y 方向（默认 X）"));
                    number(ui, "间距 mm", &mut self.spacing, 0.01);
                    ui.add(egui::Slider::new(&mut self.count, 2..=32).text(crate::localize::tr(ui.ctx(),"总数")));
                }
                _ => {
                    number(ui, "距离 / 半径 mm", &mut self.size, 0.01);
                    if name == "等距实体" {
                        ui.checkbox(&mut self.reverse, crate::localize::tr(ui.ctx(),"反向 / 向内"));
                    }
                }
            }
            ui.horizontal(|ui| {
                if crate::icons::action_button(ui,crate::icons::SwIcon::CheckOk,"✓ 应用",self.selected.is_some(),false)
                    .clicked()
                {
                    match self.modify(name) {
                        Ok(()) => {
                            self.pending_edit = None;
                            self.message = format!("{name}已应用");
                        }
                        Err(e) => self.message = e.into(),
                    }
                }
                if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消",true,false).clicked() {
                    self.pending_edit = None;
                    self.message.clear();
                }
            });
            }
            ui.separator();
        }}
        if page.is_none_or(|p|p==4){
        ui.small(crate::localize::tr(ui.ctx(),"尺寸 mm"));
        if crate::icons::action_button(ui,crate::icons::SwIcon::ProbeSensor,"检查闭合轮廓与面积",true,false).clicked() {
            self.message = match self.profile() {
                Ok(r) => format!("{} 个闭合区域，净面积 {:.3} mm²（离散轮廓；构造线除外）", r.0.len(), r.unsigned_area()),
                Err(e) => format!("轮廓待修正：{e}"),
            };
        }
        ui.horizontal_wrapped(|ui| {
            if crate::icons::action_button(ui,crate::icons::SwIcon::Undo,"撤销",true,false).clicked() {
                self.history(false)
            }
            if crate::icons::action_button(ui,crate::icons::SwIcon::Redo,"重做",true,false).clicked() {
                self.history(true)
            }
            if crate::icons::action_button(ui,crate::icons::SwIcon::ZoomFit,"适配 F",true,false).clicked() {
                self.fit = true
            }
        });
        }
        if page.is_none_or(|p|p==2){
        ui.small(format!("{} v{} · {}",crate::localize::tr(ui.ctx(),"草图"),self.drawing.version,self.drawing.plane.code())).on_hover_text(crate::localize::tr_message(ui.ctx(),format!("草图 UUID {}",self.drawing.id)));
        ui.label(crate::localize::tr(ui.ctx(),"草图平面（新空草图）"));
        let mut plane=self.drawing.plane;
        let can_choose=self.drawing.version==0&&self.drawing.curves.is_empty()&&self.points.is_empty()&&self.drawing.global_constraints.is_none();
        ui.add_enabled_ui(can_choose,|ui|ui.horizontal(|ui|for v in [SketchPlane::XY,SketchPlane::XZ,SketchPlane::YZ]{ui.selectable_value(&mut plane,v,v.code());}));
        if plane!=self.drawing.plane{let mut d=self.drawing.clone();d.plane=plane;if let Err(e)=self.change(d){self.message=e.into();}else{self.fit=true;}}
        ui.small(format!("{} {} · {} {}",crate::localize::tr(ui.ctx(),"偏移轴"),self.drawing.plane.offset_axis(),crate::localize::tr(ui.ctx(),"拉伸法向"),self.drawing.plane.normal()));
        if !can_choose{ui.small(crate::localize::tr(ui.ctx(),"现有图元的工作平面已固定；新建空草图选择其他平面。"));}
        egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"工作平面坐标与旋转")).default_open(page==Some(2)).show(ui,|ui| {
            let mut f=self.drawing.frame;
            let mut changed=number(ui,if self.drawing.plane.is_xy(){"原点 X（工程mm）"}else{"平面原点 U mm"},&mut f.origin_x_mm,-1e7);
            changed|=number(ui,if self.drawing.plane.is_xy(){"原点 Y（工程mm）"}else{"平面原点 V mm"},&mut f.origin_y_mm,-1e7);
            changed|=ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),if self.drawing.plane.is_xy(){"绕Z旋转角（°，逆时针为正）"}else{"平面内旋转角（°）"}));ui.add(egui::DragValue::new(&mut f.rotation_deg).range(-360.0..=360.0).max_decimals(3)).changed()}).inner;
            if crate::icons::action_button(ui,crate::icons::SwIcon::Reopen,"重置工作平面XY坐标",true,false).clicked() { f=XYFrame::default(); changed=true; }
            if changed { let mut d=self.drawing.clone();d.frame=f;if let Err(e)=self.change(d){self.message=e.into();}else{self.fit=true;} }
        });
        ui.horizontal(|ui| {
            ui.label(crate::localize::tr(ui.ctx(),"草图名称"));
            ui.add(egui::TextEdit::singleline(&mut self.sketch_name_draft).desired_width(104.));
            if crate::icons::action_button(ui,crate::icons::SwIcon::NoteAnnotation,"设置名称",true,false).clicked() {
                let mut d = self.drawing.clone(); d.name = self.sketch_name_draft.trim().into();
                if let Err(e) = self.change(d) { self.message = e.into(); }
            }
        });
        let mut z = self.drawing.z;
        if number(ui, if self.drawing.plane.is_xy(){"XY 标高"}else{"工作平面偏移 mm"}, &mut z, -1e7) {
            let mut d = self.drawing.clone(); d.z = z;
            if let Err(e) = self.change(d) { self.message = e.into(); }
        }
        }
        if page.is_none_or(|p|p==3){egui::CollapsingHeader::new(crate::localize::tr(ui.ctx(),"草图参数与方程式（mm）")).default_open(page==Some(3)).show(ui, |ui| {
            let defs: Vec<_> = self.drawing.params.defs.values().cloned().collect();
            for param in defs {
                if ui.selectable_label(false,format!("{} = {} → {} mm", param.name, param.expression, self.drawing.params.get(&param.name).unwrap_or_default())).clicked() {
                    self.parameter_name = param.name;
                    self.parameter_expression = param.expression;
                }
            }
            ui.label(crate::localize::tr(ui.ctx(),"参数名称（英文/数字/下划线）"));
            ui.text_edit_singleline(&mut self.parameter_name);
            ui.label(crate::localize::tr(ui.ctx(),"表达式，如 span_mm * 2 + 20"));
            ui.text_edit_singleline(&mut self.parameter_expression);
            ui.horizontal(|ui| {
                if crate::icons::action_button(ui,crate::icons::SwIcon::SaveDisk,"保存草图参数",true,false).clicked() {
                    let name = self.parameter_name.clone(); let expr = self.parameter_expression.clone();
                    match self.set_sketch_parameter(&name, &expr) {
                        Ok(()) => self.message = "草图参数已重算；应用草图后才写入工程".into(),
                        Err(e) => self.message = e,
                    }
                }
                if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"删除草图参数",true,false).clicked() {
                    let name = self.parameter_name.clone();
                    if let Err(e) = self.delete_sketch_parameter(&name) { self.message = e.into(); }
                }
            });
        });
        }
        if page.is_none_or(|p|p==1){
        number(ui, "捕捉 mm", &mut self.snap, 0.);
        if self.tool == Poly {
            ui.add(egui::Slider::new(&mut self.sides, 3..=32).text(crate::localize::tr(ui.ctx(),"边数")));
        }
        if self.tool == Text {
            ui.text_edit_singleline(&mut self.text);
        }
        ui.separator();
        let labels=self.drawing.curves.iter().enumerate().map(|(i,c)|format!("{} · {}{}",i+1,crate::localize::tr(ui.ctx(),c.kind.title()),if c.construction{crate::localize::tr(ui.ctx(),"（构造）")}else{""})).collect::<Vec<_>>();
        let mut selected=self.selected.unwrap_or(usize::MAX);
        egui::ScrollArea::vertical().id_salt("cad-elements").max_height(122.).show(ui,|ui|{
            let nodes=labels.iter().enumerate().map(|(i,label)|crate::compact_ui::TreeEntry::new(i,label,SwIcon::TreePart)).collect::<Vec<_>>();
            if crate::compact_ui::tree(ui,"图元",&nodes,&mut selected){self.selected=Some(selected);self.tool=Pick;self.points.clear();}
        });
        if let Some(i) = self.selected {
            let mut d = self.drawing.clone();
            let (prior, after) = d.curves.split_at_mut(i);
            let c = &mut after[0];
            let mut changed = false;
            ui.separator();
            ui.strong(format!("{} · {}", i + 1, crate::localize::tr(ui.ctx(),c.kind.title())));
            ui.small(format!("ID {:.8}",c.id.to_string())).on_hover_text(c.id.to_string());
            ui.small(crate::localize::tr_message(ui.ctx(),match local_freedom(c) {
                Some(n) => format!("局部自由度 {n}"),
                None => "该曲线的局部自由度尚未建模".to_string(),
            }));
            if c.kind != Text {
                if c.kind==RefPoint { ui.small(crate::localize::tr(ui.ctx(),"参考点")); }
                else { changed |= ui.checkbox(&mut c.construction,crate::localize::tr(ui.ctx(),"构造线")).changed(); }
                let old = c.rule;
                egui::ComboBox::from_id_salt("constraint")
                    .height(300.)
                    .selected_text(crate::localize::tr(ui.ctx(),rule_name(old)))
                    .show_ui(ui, |ui| {
                        for rule in [
                            Rule::Free,
                            Rule::Fixed,
                            Rule::Horizontal,
                            Rule::Vertical,
                            Rule::Collinear,
                            Rule::Coincident,
                            Rule::Parallel,
                            Rule::Perp,
                            Rule::Equal,
                            Rule::Concentric,
                            Rule::TangentLeft,
                            Rule::TangentRight,
                        ] {
                            let enabled = rule.compatible(c.kind) && (!rule.requires_reference() || prior.iter().any(|r| r.kind == rule.target_kind(c.kind)));
                            if enabled {
                                ui.selectable_value(&mut c.rule, rule, crate::localize::tr(ui.ctx(),rule_name(rule)));
                            }
                        }
                    });
                changed |= old != c.rule;
                if c.rule.requires_reference() {
                    let target_kind=c.rule.target_kind(c.kind);
                    if old != c.rule && (old.target_kind(c.kind)!=target_kind || !old.requires_reference()) {
                        c.reference = prior.iter().rposition(|r| r.kind == target_kind);
                        c.reference_id = c.reference.map(|j| prior[j].id);
                    }
                    egui::ComboBox::from_id_salt("constraint-target")
                        .selected_text(crate::localize::tr_message(ui.ctx(),format!("参考 #{}",c.reference.unwrap_or(0)+1)))
                        .show_ui(ui, |ui| {
                            for (j, t) in prior.iter().enumerate().filter(|(_, r)| r.kind == target_kind)
                            {
                                if ui.selectable_value(&mut c.reference, Some(j), format!("#{} {}", j + 1, crate::localize::tr(ui.ctx(),t.kind.title()))).changed() {
                                    c.reference_id = Some(t.id); changed = true;
                                }
                            }
                        });
                }
                if c.rule.tangent_side().is_some() {
                    ui.small(crate::localize::tr(ui.ctx(),"以有向参照直线的无限延长线为基准，左/右侧固定；直径可独立修改。"));
                }else if c.rule==Rule::Collinear {
                    ui.small(crate::localize::tr(ui.ctx(),"起终点在同一参照直线，长度独立；不要求线段相接。"));
                }
                if c.kind!=RefPoint { changed |= ui.checkbox(&mut c.dim, crate::localize::tr(ui.ctx(),"显示尺寸标注")).changed(); }
            }
            ui.add_enabled_ui(c.rule != Rule::Fixed, |ui| {
                if c.kind == Text {
                    changed |= ui.text_edit_singleline(&mut c.text).changed();
                } else if !matches!(c.kind,Path|RefPoint) {
                    let mut n = c.measure();
                    let title = match c.kind {
                        Circle | Circle3 => "直径 Ø",
                        Ellipse => "第一轴直径 A",
                        ArcSlot => "中心线半径 R",
                        Arc => "半径 R",
                        Rect | Center => "宽度",
                        Poly => "外接半径",
                        Spline => "控制边长",
                        _ => "长度",
                    };
                    if c.rule != Rule::Equal && c.dimension_expr.is_none() && number(ui, title, &mut n, 0.01) {
                        c.resize(n);
                        c.dim = true;
                        changed = true;
                    }
                    if c.kind==Line {
                        let v=c.pts[1]-c.pts[0];let mut angle=v.y.atan2(v.x).to_degrees();
                        ui.add_enabled_ui(matches!(c.rule,Rule::Free|Rule::Equal|Rule::Coincident),|ui| {
                            if ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"局部方向角（°）"));ui.add(egui::DragValue::new(&mut angle).range(-180.0..=180.0).max_decimals(3)).changed()}).inner {
                                if c.set_line_angle(angle).is_ok(){changed=true;}
                            }
                        });
                    }
                    if matches!(c.kind, Rect | Center) {
                        let scale = if c.kind == Center { 2. } else { 1. };
                        let dy = c.pts[1].y - c.pts[0].y;
                        let mut h = dy.abs() * scale;
                        if number(ui, "高度", &mut h, 0.01) {
                            c.pts[1].y = c.pts[0].y + dy.signum() * h / scale;
                            c.dim = true;
                            changed = true;
                        }
                    }
                    if c.kind == Ellipse {
                        let mut b = 2. * len(c.pts[2] - c.pts[0]);
                        if number(ui, "第二轴直径 B", &mut b, 0.01) {
                            c.pts[2] = c.pts[0] + unit(c.pts[2] - c.pts[0]) * (b / 2.);
                            c.dim = true;
                            changed = true;
                        }
                    }
                    if c.kind == ArcSlot {
                        let mut w = 2. * len(c.pts[3] - c.pts[2]);
                        if number(ui, "弧槽总宽", &mut w, 0.01) {
                            c.pts[3] = c.pts[2] + unit(c.pts[3] - c.pts[2]) * (w / 2.);
                            c.dim = true;
                            changed = true;
                        }
                    }
                    if c.kind == Slot {
                        let mut w = len(c.pts[2] - c.pts[1]) * 2.;
                        if number(ui, "槽宽", &mut w, 0.01) {
                            c.pts[2] = c.pts[1] + unit(c.pts[2] - c.pts[1]) * (w / 2.);
                            changed = true
                        }
                    }
                    if c.kind == Poly {
                        changed |= ui
                            .add(egui::Slider::new(&mut c.sides, 3..=32).text(crate::localize::tr(ui.ctx(),"边数")))
                            .changed();
                    }
                }
                ui.collapsing(crate::localize::tr(ui.ctx(),"控制点坐标"), |ui| {
                    for (j, q) in c.pts.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("P{}", j + 1));
                            changed |= ui.add(egui::DragValue::new(&mut q.x)).changed();
                            changed |= ui.add(egui::DragValue::new(&mut q.y)).changed();
                        });
                    }
                });
            });
            if changed {
                if let Err(err) = self.change(d) {
                    self.message = err.into();
                }
            }
            if let Some(c) = self.drawing.curves.get(i) {
                if self.binding_target != Some(c.id) {
                    self.binding_target = Some(c.id);
                    self.binding_expression = c.dimension_expr.clone().unwrap_or_default();
                }
                if supports_dimension_expression(c) || c.dimension_expr.is_some() {
                    ui.label(crate::localize::tr(ui.ctx(),"尺寸表达式 mm"));
                    ui.text_edit_singleline(&mut self.binding_expression);
                    ui.horizontal_wrapped(|ui| {
                        if crate::icons::action_button(ui,crate::icons::SwIcon::Chain,"应用尺寸表达式",true,false).clicked() {
                            let expr = self.binding_expression.clone();
                            match self.bind_selected_dimension(&expr) {
                                Ok(()) => self.message = "尺寸表达式已重算".into(),
                                Err(e) => self.message = e.into(),
                            }
                        }
                        if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"解除尺寸表达式",true,false).clicked() {
                            self.binding_expression.clear();
                            if let Err(e) = self.bind_selected_dimension("") { self.message = e.into(); }
                        }
                    });
                }
            }
            if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"删除对象  Del",true,false).clicked() {
                self.remove(i);
            }
        }
        }
        ui.separator();
        match self.profile() {
            Ok(area) => {
                ui.colored_label(
                    SW_OK,
                    crate::localize::tr_message(ui.ctx(),format!("{} 个区域 · {:.2} mm²", area.0.len(), area.unsigned_area())),
                );
            }
            Err(e) => {ui.label(crate::localize::tr_message(ui.ctx(),e));}
        }
    }
}
fn rule_name(r: Rule) -> &'static str {
    match r {
        Rule::Free => "几何关系 · 自由",
        Rule::Fixed => "固定",
        Rule::Horizontal => "水平",
        Rule::Vertical => "竖直",
        Rule::Parallel => "平行",
        Rule::Perp => "垂直",
        Rule::Equal => "等长 / 等径",
        Rule::Coincident => "起点重合于参考终点",
        Rule::Concentric => "同心",
        Rule::Collinear => "共线",
        Rule::TangentLeft => "圆-直线相切（左侧）",
        Rule::TangentRight => "圆-直线相切（右侧）",
    }
}

impl EngCraftDesktopApp {
    pub(super) fn export_snapshot(&self) -> ProjectDocument {
        // Saving/exporting a project must not silently commit a work-in-progress sketch.
        let mut snapshot = self.doc.clone();
        snapshot.recovery_cad_draft = serde_json::Value::Null;
        snapshot.simulation_casebook=self.simulation_book_snapshot();
        // Never serialize a stale analysis completion flag even between UI frames.
        if self.analysis_evidence().0=="REVIEW"{
            snapshot.workflow.needs_review[4]=true;
            for i in [4,9]{if snapshot.workflow.steps[i]==eng_bundle::StepStatus::Done{snapshot.workflow.steps[i]=eng_bundle::StepStatus::Pending;snapshot.workflow.needs_review[i]=true;}}
        }
        snapshot
    }
    pub(super) fn recovery_snapshot(&self) -> ProjectDocument {
        let mut snapshot = self.export_snapshot();
        if self.sketch_has_draft() {
            snapshot.recovery_cad_draft = serde_json::to_value(&self.cad.drawing)
                .expect("validated drawing is serializable");
        }
        snapshot
    }
    pub(super) fn sketch_has_draft(&self) -> bool {
        self.cad.editing && (self.cad.drawing != self.cad.saved || self.cad.needs_id_migration)
    }
    fn sketch_storage_ok(&mut self) -> bool {
        if let Some(e) = self.cad.storage_error.clone() {
            self.notify(format!("草图库无法安全读取：{e}；保留原工程，不允许修改草图"), true);
            return false;
        }
        true
    }
    fn new_working_sketch(&mut self) {
        if !self.sketch_storage_ok() || !self.can_leave_cad() { return; }
        if self.cad.archive.len() >= 255 && !self.doc.cad_sketch.is_null() {
            self.notify("草图库达到256项上限", true); return;
        }
        if self.active_module != ModuleId::Sketch { self.switch_module(ModuleId::Sketch); }
        self.cad.start(Pick);
        self.cad.push(self.cad.drawing.clone());
        self.cad.drawing = Drawing { z: self.cad.saved.z, plane:self.cad.saved.plane, frame: self.cad.saved.frame,
            name: format!("草图 {}", self.cad.archive.len() + if self.doc.cad_sketch.is_null() { 1 } else { 2 }),
            ..Default::default() };
        self.cad.sketch_name_draft = self.cad.drawing.name.clone();
        self.sidebar.pages[0]=2;
        self.cad.binding_target = None;
        self.cad.selected = None;
        self.cad.fit = true;
        self.left(LeftTab::PropertyMgr);
        self.notify("已新建独立工作草图；应用后保留已有草图，放弃则恢复原选择", false);
    }
    fn select_committed_sketch(&mut self, id: Uuid) {
        if !self.sketch_storage_ok() || !self.can_leave_cad() { return; }
        if self.cad.drawing.id == id { return; }
        let Some(index) = self.cad.archive.iter().position(|d| d.id == id) else {
            self.notify("所选草图不存在", true); return;
        };
        let wanted = self.cad.archive.remove(index);
        let previous = std::mem::replace(&mut self.cad.drawing, wanted);
        self.cad.archive.push(previous);
        self.cad.saved = self.cad.drawing.clone();
        self.cad.undo.clear(); self.cad.redo.clear();
        self.cad.binding_target = None; self.cad.selected = None;
        self.cad.sketch_name_draft = self.cad.drawing.name.clone();
        self.cad.points.clear(); self.cad.drag = None;
        self.cad.tool = Pick; self.cad.fit = true;
        self.cad.region_index = None; self.cad.preview = None; self.cad.preview_key = None;
        self.cad.write_sketch(&mut self.doc);
        self.notify(format!("已选定 {} v{}；该选择不修改已应用几何或工程修订",self.cad.drawing.name,self.cad.drawing.version),false);
    }
    pub(super) fn edit_entity_source_sketch(&mut self, entity_id: Uuid) {
        if !self.sketch_storage_ok() || !self.can_leave_cad() { return; }
        let source=self.doc.entities.iter().find(|e|e.id==entity_id).and_then(|e| {
            let id=Uuid::parse_str(e.property_overrides.get("cad.source_sketch_id")?).ok()?;
            let version=e.property_overrides.get("cad.source_sketch_version").cloned().unwrap_or_else(||"未知".into());
            Some((id,version))
        });
        let Some((id,version))=source else { self.notify("该构件没有可追溯的来源草图记录",true); return; };
        if id != self.cad.drawing.id { self.select_committed_sketch(id); }
        if self.cad.drawing.id != id || self.doc.cad_sketch.is_null() {
            self.notify("来源草图不存在；不会打开另一个草图冒充来源",true); return;
        }
        self.selected_id=Some(entity_id);
        self.cad_open(Pick);
        self.notify(format!("当前来源草图 {} v{}；实体记录源版本 v{}。编辑当前版本，不覆盖历史实体。",self.cad.drawing.name,self.cad.drawing.version,version),self.cad.drawing.version.to_string()!=version);
    }
    fn nrm2_sketch_intent_ui(&mut self,ui:&mut Ui){
        use eng_qto::nrm2::{Intent,Kind};
        ui.strong(crate::localize::tr(ui.ctx(),"NRM2 设计意向"));ui.small(crate::localize::tr(ui.ctx(),"草图先选工作项目，保留原名称和UUID；实体仍须复核"));
        let old=self.cad.drawing.clone();let mut choice=self.cad.drawing.nrm2_intent.clone();let mut steel=self.cad.drawing.steel_intent.clone();
        ui.horizontal_wrapped(|ui|{if ui.selectable_label(choice.is_none()&&steel.is_none(),crate::localize::tr(ui.ctx(),"未设定")).clicked(){choice=None;steel=None;}for kind in [Kind::Slab,Kind::Wall,Kind::Beam,Kind::Column]{if ui.selectable_label(choice.as_ref().is_some_and(|i|i.kind==kind),format!("11/{} · {}",kind.item(),crate::localize::tr(ui.ctx(),kind.label()))).clicked(){steel=None;let old=choice.take();choice=Some(Intent{kind,grade:old.as_ref().map(|x|x.grade.clone()).unwrap_or_default(),location:old.as_ref().map(|x|x.location.clone()).unwrap_or_default()});}}});
        if let Some(i)=&mut choice{ui.label(crate::localize::tr(ui.ctx(),"混凝土等级（可待核）"));ui.text_edit_singleline(&mut i.grade);ui.label(crate::localize::tr(ui.ctx(),"工程部位"));ui.text_edit_singleline(&mut i.location);ui.label(i.suggested_name());}
        if choice.as_ref().is_some_and(|i|!i.valid()){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"NRM2设计意向字段超界"));return;}
        use eng_qto::nrm2_steel as ws;
        ui.horizontal_wrapped(|ui|for k in [ws::Kind::Beam,ws::Kind::Column]{
          if ui.selectable_label(steel.as_ref().is_some_and(|i|i.kind==k),format!("15 · {}",if crate::localize::english(ui.ctx()){k.en()}else{k.zh()})).clicked(){choice=None;let prev=steel.take();steel=Some(ws::Intent{kind:k,scope:prev.as_ref().map(|p|p.scope).unwrap_or(ws::Scope::Framed),grade:prev.as_ref().map(|p|p.grade.clone()).unwrap_or_default(),location:prev.as_ref().map(|p|p.location.clone()).unwrap_or_default()});}
        });
        if let Some(i)=&mut steel{
          ui.horizontal_wrapped(|ui|for scope in [ws::Scope::Framed,ws::Scope::Isolated]{ui.selectable_value(&mut i.scope,scope,if crate::localize::english(ui.ctx()){scope.en()}else{scope.zh()});});
          ui.label(crate::localize::tr(ui.ctx(),"钢材等级"));ui.text_edit_singleline(&mut i.grade);ui.label(crate::localize::tr(ui.ctx(),"工程部位"));ui.text_edit_singleline(&mut i.location);ui.label(i.suggested_name());
          if !i.valid(){return;}
        }
        if choice!=old.nrm2_intent||steel!=old.steel_intent{self.cad.push(old);self.cad.drawing.nrm2_intent=choice;self.cad.drawing.steel_intent=steel;}
    }
    fn sketch_library_ui(&mut self, ui: &mut Ui) {
        let in_draft = self.sketch_has_draft() || self.pending_sketch_edit() || self.unconfirmed_feature();
        if self.cad.storage_error.is_some() { ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"草图库数据无法安全读取")); return; }
        let active = if self.doc.cad_sketch.is_null() { None } else { Some(if in_draft { &self.cad.saved } else { &self.cad.drawing }) };
        let mut entries: Vec<_> = self.cad.archive.iter().chain(active).map(|d| (d.id,format!("{} · {} v{} · {}",d.name,d.plane.code(),d.version,&d.id.to_string()[..8]))).collect();
        entries.sort_by(|a,b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        ui.label(crate::localize::tr_message(ui.ctx(),format!("已应用草图库：{} 项", entries.len())));
        if crate::icons::action_button(ui,crate::icons::SwIcon::NewDoc,"新草图",!in_draft,false).clicked() { self.new_working_sketch(); }
        for (id,label) in entries {
            if ui.add_enabled_ui(!in_draft,|ui|ui.selectable_label(self.cad.drawing.id == id,label)).inner.on_disabled_hover_text(crate::localize::tr(ui.ctx(),"先应用或放弃当前工作草图 / 取消预览")).clicked() {
                self.select_committed_sketch(id);
            }
        }
    }
    fn apply_sketch(&mut self) {
        if !self.sketch_storage_ok() { return; }
        if !self.cad.editing || self.pending_sketch_edit() {
            self.notify("请先结束当前草图编辑操作", true);
            return;
        }
        if self.sketch_has_draft() {
            if self.cad.drawing.version == u64::MAX { self.notify("草图版本号已达上限",true); return; }
            let mut validated = self.cad.drawing.clone();
            if !validated.z.is_finite() {
                self.notify("草图标高无效", true);
                return;
            }
            if let Err(err) = validate_drawing(&mut validated) {
                self.notify(err, true);
                return;
            }
            self.cad.drawing = validated;
            let stale = self.mark_source_sketch_stale();
            self.cad.finish(&mut self.doc);
            self.recompute_all();
            self.cad.start(Pick);
            if stale > 0 {
                self.notify(format!("草图已提交；{stale} 件旧实体标记草图已变更，请重建后复核工程量"), true);
            } else { self.notify("草图已提交，可保存工程或继续绘制", false); }
        } else {
            self.notify("草图无未提交修改", false);
        }
    }
    pub(super) fn cad_shortcut(&mut self, key: &str) {
        match key {
            "L" => self.cad_open(Line),
            "R" => self.cad_open(Rect),
            "center" => self.cad_open(Center),
            "C" => self.cad_open(Circle),
            "A" => self.cad_open(Arc),
            "D" => self.cad_open(Dim),
            "E" => self.cad_feature(Op::Boss),
            _ => {}
        }
    }
    fn mark_source_sketch_stale(&mut self) -> usize {
        if self.cad.drawing == self.cad.saved || self.cad.drawing.id != self.cad.saved.id { return 0; }
        let prior = self.cad.saved.id.to_string();
        let mut count = 0;
        for entity in &mut self.doc.entities {
            if entity.property_overrides.get("cad.source_sketch_id") == Some(&prior) {
                entity.property_overrides.insert("cad.source_sketch_stale".into(), "true".into());
                count += 1;
            }
        }
        count
    }
    pub(super) fn can_leave_cad(&mut self) -> bool {
        if self.drawing.has_pending_edit(){
            self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;
            self.notify("请先完成或取消图纸候选；原候选保留",true);return false;
        }
        if self.sketch_has_draft() || self.pending_sketch_edit() || self.unconfirmed_feature() {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.notify("请先应用或放弃草图 / 确认或取消特征，未经确认不会提交", true);
            return false;
        }
        true
    }
    pub(super) fn cad_leave(&mut self) {
        if !self.can_leave_cad() { return; }
        self.cad.editing = false;
        self.cad.selected = None;
        self.cad.points.clear();
        self.cad.drag = None;
        self.cad.op = Op::None;
        self.cad.model.copies.clear();
        self.cad.region_index = None;
        self.cad.preview = None;
        self.cad.preview_key = None;
    }
    fn discard_sketch(&mut self) {
        if self.cad.global_draft.is_some(){self.notify("请先取消或确认全局约束候选",true);return;}
        self.cad.drawing = self.cad.saved.clone();
        self.cad.selected = None;
        self.cad.drag = None;
        self.cad.editing = false;
        self.cad.pending_edit=None;
        self.cad.sketch_transform_preview=None;
        self.cad.undo.clear();
        self.cad.redo.clear();
        self.discard_feature();
        self.left(LeftTab::FeaturePbs);
        self.notify("已放弃本次草图，保留上次应用版本", false);
    }
    fn cad_open(&mut self, tool: Tool) {
        if self.cad.part_draft.is_some(){self.notify("请先确认或取消实体候选",true);return;}
        if self.cad.global_draft.is_some(){self.notify("请先取消或确认全局约束候选",true);return;}
        if self.cad.sketch_transform_preview.is_some(){self.cad.message="请先确认或取消草图变换候选".into();return;}
        if !self.sketch_storage_ok() { return; }
        if self.active_module != ModuleId::Sketch {
            if !self.can_leave_cad() { return; }
            self.switch_module(ModuleId::Sketch);
        }
        self.active_command = ActiveCommand::None;
        self.vp.end_rectangle();
        self.cad.start(tool);
        self.cad.region_index = None;
        self.left_pane_visible = true;
        self.left_tab = LeftTab::PropertyMgr;
    }
    fn cad_feature(&mut self, op: Op) {
        if !self.sketch_storage_ok() { return; }
        if self.sketch_has_draft() || self.pending_sketch_edit() || self.unconfirmed_feature() {
            self.notify("请先应用草图，或确认/取消已有特征预览；尚未提交任何修改", true);
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            return;
        }
        if !self.cad.drawing.plane.is_xy(){
            // The familiar Extrude action routes to the real normal-extrusion
            // adapter; the legacy XY engine remains guarded underneath.
            if op==Op::Boss{if self.active_module!=ModuleId::Features{if !self.can_leave_cad(){return;}self.switch_module(ModuleId::Features);}self.begin_part_kernel();return;}
            if matches!(op,Op::Revolve|Op::Sweep|Op::Loft|Op::Rib|Op::Cut){self.notify("非XY草图请使用FreeCAD真实实体成形；旧水平层特征不得错误平铺",true);return;}
        }
        if self.active_module != ModuleId::Features {
            if !self.can_leave_cad() { return; }
            self.switch_module(ModuleId::Features);
        }
        self.active_command = ActiveCommand::None;
        self.cad.op = op;
        let m = &mut self.cad.model;
        m.copies.clear();
        m.merge_target=None;
        m.difference_preview_inputs=None;
        m.feature_preview_input=None;
        m.end_world_z=None;
        m.grid_rows=2;m.grid_pitch_y=1000.;m.grid_reverse_y=false;
        m.axis = if op == Op::Mirror { 1 } else { 0 };
        m.midpoint = false;
        m.angle = 360.;
        m.merge = false;
        m.counterbore = false;
        m.bore_d = 40.;
        m.bore_h = 8.;
        m.name.clear();
        m.level = "L01".into();
        m.group = "Sketch-Generated".into();
        m.category = None;
        m.material = None;
        if op==Op::Boss{if let Some(intent)=&self.cad.drawing.nrm2_intent{m.category=Some(intent.kind.category());m.name=intent.suggested_name();}if let Some(intent)=&self.cad.drawing.steel_intent{m.category=Some(intent.kind.category());m.name=intent.suggested_name();}}
        self.cad.region_index = None;
        self.cad.elevation = if op == Op::Mirror {
            5000.
        } else {
            self.cad.drawing.z
        };
        self.cad.preview = None;
        self.cad.preview_error = None;
        self.cad.preview_key = None;
        self.cad.message.clear();
        self.left_pane_visible = true;
        self.left_tab = LeftTab::PropertyMgr;
        self.vp.mode = ViewportMode::Single3D;
        self.vp.fit_next = true;
        self.cad.size = match op {
            Op::Revolve => 0.,
            Op::Hole => 24.,
            Op::Draft => 2.,
            _ => 10.,
        };
        self.cad.reverse = false;
        if op == Op::CircularPattern {self.cad.hole=p(0.,0.);self.cad.model.angle=90.;self.cad.count=4;}
        if let Some(e) = self
            .doc
            .entities
            .iter()
            .find(|e| Some(e.id) == self.selected_id)
        {
            self.cad.hole = p(mm(e.dims.length) / 2., mm(e.dims.width) / 2.);
            if op == Op::Split { self.cad.elevation=mm(e.origin.z)+mm(e.dims.height)*0.5; }
            if op == Op::CircularPattern {
                self.cad.hole = p(0.,0.); self.cad.model.angle = 90.; self.cad.count = 4;
            }
            if op == Op::RectangularPattern {self.cad.spacing=mm(e.dims.length)+1000.;self.cad.model.grid_pitch_y=mm(e.dims.width)+1000.;self.cad.count=2;}
            if op == Op::Pattern {
                self.cad.spacing = mm(e.dims.length) + 1200.;
                self.cad.count = 2;
            }
        }
    }
    pub(super) fn sketch_ribbon(&mut self,ui:&mut Ui){let pending=self.cad.global_draft.is_some();ui.add_enabled_ui(!pending,|ui|self.sketch_ribbon_commands(ui));}
    fn sketch_ribbon_commands(&mut self, ui: &mut Ui) {
        for (tool, icon, title) in [
            (Pick, SwIcon::TreePlane, "草图绘制"),
            (Dim, SwIcon::SmartDimension, "智能尺寸"),
            (Line, SwIcon::SketchLine, "直线"),
            (Rect, SwIcon::SketchRect, "矩形"),
            (Center, SwIcon::CenterRect, "中心矩形"),
            (Circle, SwIcon::SketchCircle, "圆"),
            (Arc, SwIcon::SketchArc, "圆弧"),
            (Slot, SwIcon::SketchSlot, "直槽口"),
            (Poly, SwIcon::SketchPolygon, "多边形"),
            (Spline, SwIcon::SketchSpline, "样条曲线"),
            (Text, SwIcon::SketchText, "文字"),
            (RefPoint, SwIcon::TreeOrigin, "参考点"),
            (Trim, SwIcon::SketchTrim, "剪裁实体"),
        ] {
            if sw_ribbon_btn(
                ui,
                icon,
                title,
                self.cad.editing && self.cad.pending_edit.is_none() && self.cad.tool == tool,
            )
            .clicked()
            {
                self.cad_open(tool);
            }
        }
        sw_ribbon_flyout_btn(ui,"r18a_sketch_transform",SwIcon::SketchRotate,"草图变换",
            self.cad.pending_edit.is_some_and(|n|SKETCH_TRANSFORMS.contains(&n)),false,|ui|{
            ui.horizontal(|ui|{
                for (icon,name) in [(SwIcon::Move,"移动草图对象"),(SwIcon::Copy,"复制草图对象"),
                    (SwIcon::SketchRotate,"旋转草图对象"),(SwIcon::RoundPattern,"草图圆周阵列")]{
                    if crate::icons::action_button(ui,icon,name,true,self.cad.pending_edit==Some(name)).clicked(){
                        if self.cad.sketch_transform_preview.is_some(){self.cad.message="请先确认或取消草图变换候选".into();}
                        else{self.cad_open(Pick);self.cad.pending_edit=Some(name);}
                    }
                }
            });
        });
        sw_ribbon_flyout_btn(ui,"r18c_group_edit",SwIcon::SketchPattern,"草图集合编辑",
            self.cad.pending_edit.is_some_and(is_sketch_group_edit),false,|ui|{
            ui.horizontal(|ui|{
                for (icon,name) in [(SwIcon::Move,"集合移动"),(SwIcon::Copy,"集合复制"),
                    (SwIcon::SketchMirror,"任意直线镜像"),(SwIcon::SketchPattern,"矩形草图阵列")]{
                    if crate::icons::action_button(ui,icon,name,true,self.cad.pending_edit==Some(name)).clicked(){
                        if self.cad.sketch_transform_preview.is_some(){self.cad.message="请先确认或取消草图变换候选".into();}
                        else{self.cad_open(Pick);self.cad.pending_edit=Some(name);self.cad.sketch_transform.members.clear();}
                    }
                }
            });
        });
        sw_ribbon_flyout_btn(ui,"r18b_line_edit",SwIcon::SketchFillet,"直线边界编辑",
            self.cad.pending_edit.is_some_and(is_sketch_pair_edit),false,|ui|{
            ui.horizontal(|ui|{
                for (icon,name) in [(SwIcon::SketchFillet,"两线圆角"),(SwIcon::FeatureChamfer,"两线倒角"),
                    (SwIcon::ExtendLine,"延伸至直线边界"),(SwIcon::SketchTrim,"修剪至直线边界")]{
                    if crate::icons::action_button(ui,icon,name,true,self.cad.pending_edit==Some(name)).clicked(){
                        if self.cad.sketch_transform_preview.is_some(){self.cad.message="请先确认或取消草图变换候选".into();}
                        else{self.cad_open(Pick);self.cad.pending_edit=Some(name);self.cad.sketch_transform.other=None;self.cad.sketch_transform.start_endpoint=false;}
                    }
                }
            });
        });
        sw_ribbon_flyout_btn(ui, "sketch_curves_01b", SwIcon::SketchCircle, "高级曲线", false, false, |ui| {
            for tool in [Circle3, Ellipse, ArcSlot] {
                if ui.button(crate::localize::tr(ui.ctx(),tool.title())).on_hover_text(crate::localize::tr(ui.ctx(),tool.hint())).clicked() {
                    self.cad_open(tool);
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if sw_ribbon_btn(ui,SwIcon::GlobalSketchSolver,"FreeCAD全局约束",self.cad.drawing.global_constraints.is_some()).clicked(){self.begin_global_solver();}
        if sw_ribbon_btn(ui, SwIcon::SketchRelations, "几何关系", false)
            .clicked()
        {
            self.cad_open(Pick);
            self.cad.message = "选中对象后，在左侧几何关系菜单选择约束".into();
        }
        for (icon, name) in [
            (SwIcon::SketchFillet, "草图圆角"),
            (SwIcon::FeatureChamfer, "草图倒角"),
            (SwIcon::SketchOffset, "等距实体"),
            (SwIcon::ExtendLine, "延伸实体"),
            (SwIcon::SplitLine, "分割实体"),
            (SwIcon::SketchMirror, "镜像实体"),
            (SwIcon::SketchPattern, "草图阵列"),
        ] {
            if sw_ribbon_btn(ui, icon, name, self.cad.pending_edit == Some(name))
                .clicked()
            {
                if self.cad.sketch_transform_preview.is_some(){
                    self.cad.message="请先确认或取消草图变换候选".into();continue;
                }
                self.cad_open(Pick);
                self.cad.pending_edit = Some(name);
                self.cad.axis_y = false;
                self.cad.reverse = false;
            }
        }
        if sw_ribbon_btn(ui, SwIcon::SketchConvert, "转换实体", false)
            .clicked()
        {
            if self.cad.sketch_transform_preview.is_some(){self.cad.message="请先确认或取消草图变换候选".into();return;}
            self.cad_open(Pick);
            if let Some(e) = self
                .doc
                .entities
                .iter()
                .find(|e| Some(e.id) == self.selected_id)
            {
                if let Err(e) = self.cad.project_top_face(e) {
                    self.cad.message = e.into();
                }
            } else {
                self.cad.message = "请先选择实体".into()
            }
        }
        if sw_ribbon_btn(ui, SwIcon::CheckOk, "应用草图", false).clicked() {
            self.apply_sketch();
        }
        if sw_ribbon_btn(ui, SwIcon::Complete, "完成草图", false).clicked() {
            self.mark_and_advance(eng_bundle::StepStatus::Done);
        }
        if sw_ribbon_btn(ui, SwIcon::ExtrudeBoss, "拉伸预览", false).clicked() {
            self.cad_feature(Op::Boss)
        }
        if sw_ribbon_btn(ui, SwIcon::DxfConvert, "DXF转3D", false).clicked() {
            self.task_tab = TaskTab::Dxf;
        }
    }
    pub(super) fn feature_ribbon(&mut self, ui: &mut Ui) {
        if crate::icons::action_button(ui,SwIcon::PartKernelSolid,"FreeCAD真实实体成形",!self.unconfirmed_feature(),false).clicked(){self.begin_part_kernel();}
        sw_ribbon_flyout_btn(ui,"feature_sketch_library",SwIcon::SketchRect,"草图库",false,false,|ui| self.sketch_library_ui(ui));
        sw_ribbon_flyout_btn(ui,"feature_history",SwIcon::TreePart,"特征历史",false,false,|ui| self.model_feature_history_ui(ui,None));
        sw_ribbon_flyout_btn(ui,"r18e_model_check",SwIcon::ProbeSensor,"模型检查",false,false,|ui|{
            ui.horizontal(|ui|{
                if crate::icons::action_button(ui,SwIcon::ProbeSensor,"实体几何体检",self.selected_id.is_some(),false).clicked(){self.show_model_geometry_check(ui.ctx());}
                if crate::icons::action_button(ui,SwIcon::TreePart,"实体来源追溯",self.selected_id.is_some(),false).clicked(){self.show_model_source_trace();}
            });
        });
        for (op, icon) in [
            (Op::Boss, SwIcon::ExtrudeBoss),
            (Op::Cut, SwIcon::ExtrudeCut),
            (Op::Hole, SwIcon::HoleWizard),
            (Op::Fillet, SwIcon::FeatureFillet),
            (Op::Chamfer, SwIcon::FeatureChamfer),
            (Op::Shell, SwIcon::ShellHollow),
            (Op::Draft, SwIcon::FeatureDraft),
            (Op::Revolve, SwIcon::RevolveBoss),
            (Op::Sweep, SwIcon::SweepBoss),
            (Op::Loft, SwIcon::LoftBoss),
            (Op::Rib, SwIcon::FeatureRib),
        ] {
            if crate::icons::sw_model_ribbon_btn(ui, icon, op.title(), self.cad.op == op).clicked() {
                self.cad_feature(op);
            }
        }
        if crate::icons::sw_model_ribbon_btn(ui, SwIcon::SketchRect, "编辑草图", false).clicked() {
            if let Some(id)=self.selected_id.filter(|id|self.doc.entities.iter().any(|e|e.id==*id && e.property_overrides.contains_key("cad.source_sketch_id"))) {
                self.edit_entity_source_sketch(id);
            } else { self.cad_open(Pick); }
        }
        for (redo, name) in [(false, "撤销特征"), (true, "重做特征")] {
            if crate::icons::sw_model_ribbon_btn(ui, if redo{SwIcon::Redo}else{SwIcon::Undo}, name, false)
                .clicked()
            {
                self.model_history(redo);
            }
        }
        for (op, icon) in [
            (Op::Pattern, SwIcon::LinearPattern),
            (Op::CircularPattern, SwIcon::RoundPattern),
            (Op::RectangularPattern, SwIcon::GridSolidPattern),
            (Op::Mirror, SwIcon::MirrorFeature),
            (Op::Split, SwIcon::SplitBody),
            (Op::Merge, SwIcon::MergeBody),
            (Op::Subtract, SwIcon::SubtractBody),
            (Op::Intersect, SwIcon::IntersectBody),
        ] {
            if crate::icons::sw_model_ribbon_btn(ui, icon, op.title(), self.cad.op == op).clicked() {
                self.cad_feature(op);
            }
        }
        sw_ribbon_flyout_btn(
            ui,
            "cad_presets",
            SwIcon::RevolveBoss,
            "预设特征",
            false,
            false,
            |ui| {
                ui.label(crate::localize::tr(ui.ctx(),"固定参数示例构件"));
                if ui.button(crate::localize::tr(ui.ctx(),"新建立式圆筒罐（Z轴）")).clicked() {
                    if !self.can_leave_cad() { return; }
                    self.cad_leave();
                    self.create_revolved_tank_feature();
                }
                if ui.button(crate::localize::tr(ui.ctx(),"扫描 · DN200 管道")).clicked() {
                    if !self.can_leave_cad() { return; }
                    self.cad_leave();
                    let start = self.doc.entities.len();
                    let previous = self.selected_id;
                    self.create_swept_pipe_feature();
                    self.remember_model(start, vec![], previous);
                    self.vp.fit_next = true;
                }
                if ui.button(crate::localize::tr(ui.ctx(),"放样 · 风管")).clicked() {
                    if !self.can_leave_cad() { return; }
                    self.cad_leave();
                    let start = self.doc.entities.len();
                    let previous = self.selected_id;
                    self.create_lofted_duct_feature();
                    self.remember_model(start, vec![], previous);
                    self.vp.fit_next = true;
                }
                if ui.button(crate::localize::tr(ui.ctx(),"筋 · 斜撑")).clicked() {
                    if !self.can_leave_cad() { return; }
                    self.cad_leave();
                    let start = self.doc.entities.len();
                    let previous = self.selected_id;
                    self.create_rib_brace_feature();
                    self.remember_model(start, vec![], previous);
                    self.vp.fit_next = true;
                }
            },
        );
        sw_ribbon_flyout_btn(
            ui,
            "cad_ref",
            SwIcon::RefPlane,
            "参考几何",
            self.vp.show_ref_planes,
            false,
            |ui| {
                ui.checkbox(&mut self.vp.show_ref_planes, crate::localize::tr(ui.ctx(),"基准面"));
                ui.checkbox(&mut self.vp.show_grid, crate::localize::tr(ui.ctx(),"轴网"));
                ui.checkbox(&mut self.vp.show_origin, crate::localize::tr(ui.ctx(),"原点"));
            },
        );
        if crate::icons::sw_model_ribbon_btn(ui, SwIcon::CurveHelix, "草图曲线", false).clicked() {
            self.cad_open(Spline);
        }
        if crate::icons::sw_model_ribbon_btn(ui, SwIcon::Equations, "方程式", false).clicked() {
            if !self.can_leave_cad() { return; }
            self.cad_leave();
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
        }
        sw_ribbon_flyout_btn(
            ui,
            "cad_export",
            SwIcon::ExportArrow,
            "导出模型",
            false,
            false,
            |ui| {
                ui.label(crate::localize::tr(ui.ctx(),"IFC支持已核实体；STEP需实际CAD扩展；ECP保留特征历史"));
                for (name, fmt) in [
                    ("保存 .ecp", "ecp"),
                    ("IFC 4.3", "ifc"),
                    ("IFC 4.3 · 当前构件", "ifc-selected"),
                    ("STEP AP242", "step"),
                    ("SolidCraft 实体脚本（未验证）", "solidcraft"),
                    ("模型包络预览 JSON（非脚本）", "model-envelope"),
                    ("MuJoCo 静态可视包络（无碰撞）", "mjcf-envelope"),
                ] {
                    if ui.button(crate::localize::tr(ui.ctx(),name)).clicked() {
                        self.export_format(fmt);
                    }
                }
            },
        );
    }

    pub(super) fn cad_panel(&mut self, ui: &mut Ui) {
        if self.cad.model.rebuild.is_some(){self.model_rebuild_panel(ui);return;}
        if self.cad.global_draft.is_some(){self.global_solver_panel(ui);return;}
        if self.cad.part_draft.is_some(){self.part_kernel_panel(ui);return;}
        if self.cad.editing {
            let mut page=self.sidebar.pages[0];
            if self.cad.pending_edit.is_some(){page=1;}
            let nodes=[crate::compact_ui::TreeEntry::new(0,"草图库",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(1,"图元与尺寸",SwIcon::TreePart),crate::compact_ui::TreeEntry::new(2,"工作平面",SwIcon::TreePlane),crate::compact_ui::TreeEntry::new(3,"参数",SwIcon::RuleBolt),crate::compact_ui::TreeEntry::new(4,"轮廓检查",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(5,"NRM2 设计意向",SwIcon::DualTags)];
            crate::compact_ui::tree(ui,"草图",&nodes,&mut page);self.sidebar.pages[0]=page;
            ui.small(format!("{} · {} = {:.3} mm",self.cad.drawing.plane.code(),self.cad.drawing.plane.offset_axis(),self.cad.drawing.z));
            ui.small(crate::localize::tr(ui.ctx(),if self.sketch_has_draft() { "未提交" } else { "已应用 / 空草图" }));
            if let Some(g)=&self.cad.drawing.global_constraints{ui.small(g.summary());}
            ui.horizontal_wrapped(|ui| {
                if crate::icons::action_button(ui,SwIcon::ProbeSensor,"轮廓诊断",true,false).clicked(){self.profile_report();}
                if crate::icons::action_button(ui,SwIcon::CheckOk,"应用草图",true,false).clicked() {
                    self.apply_sketch();
                }
                if crate::icons::action_button(ui,SwIcon::Complete,"完成草图",true,false).clicked() {
                    self.mark_and_advance(eng_bundle::StepStatus::Done);
                }
                if crate::icons::action_button(ui,SwIcon::ExtrudeBoss,"拉伸",true,false).clicked() {
                    self.cad_feature(Op::Boss);
                }
                if crate::icons::action_button(ui,SwIcon::ExtrudeCut,"切除",true,false).clicked() {
                    self.cad_feature(Op::Cut);
                }
                if crate::icons::action_button(ui,SwIcon::ClearX,"放弃本次草图",true,false).clicked() {
                    self.discard_sketch();
                }
            });
            if self.cad.editing {if self.sidebar.pages[0]==0{self.sketch_library_ui(ui);}else if self.sidebar.pages[0]==5{self.nrm2_sketch_intent_ui(ui);}else{self.cad.properties_section(ui,Some(self.sidebar.pages[0]));}}
        } else if self.cad.op != Op::None {
            let op = self.cad.op;
            ui.heading(crate::localize::tr(ui.ctx(),op.title()));
            if matches!(op,Op::CircularPattern|Op::RectangularPattern) {ui.label(crate::localize::tr(ui.ctx(),"实体预览 · 世界坐标 mm"));}else{ui.label(crate::localize::tr_message(ui.ctx(),format!("预览 · 毫米 · 当前草图 {} v{} / XY {:.3}mm",self.cad.drawing.name,self.cad.drawing.version,self.cad.drawing.z)));}
            if ui
                .checkbox(&mut self.cad.model.context, crate::localize::tr(ui.ctx(),"同时显示周围构件"))
                .changed()
            {
                self.vp.fit_next = true;
            }
            if op == Op::Boss {
                ui.checkbox(&mut self.cad.model.merge, crate::localize::tr(ui.ctx(),"合并到目标（保留构件属性）"));
            }
            let adds_body = self.cad.adds_body();
            if adds_body {
                if let Some(intent)=&self.cad.drawing.steel_intent{ui.label(intent.suggested_name());}
                if let Some(intent)=&self.cad.drawing.nrm2_intent{ui.label(intent.suggested_name());ui.small(crate::localize::tr(ui.ctx(),"源草图NRM2意向 · 非正式清单，须复核分类材料和几何"));}
                self.bim_controls(ui);
            }
            if !adds_body {
                let selected = self
                    .doc
                    .entities
                    .iter()
                    .find(|e| Some(e.id) == self.selected_id)
                    .map_or("选择目标", |e| e.name.as_str());
                egui::ComboBox::from_id_salt("cad_target")
                    .selected_text(selected)
                    .width(190.)
                    .show_ui(ui, |ui| {
                        for e in &self.doc.entities {
                            if ui
                                .selectable_value(&mut self.selected_id, Some(e.id), &e.name)
                                .clicked()
                            {
                                if op!=Op::CircularPattern {self.cad.hole = p(mm(e.dims.length) / 2., mm(e.dims.width) / 2.);}
                                self.vp.fit_next = true;
                            }
                        }
                    });
            }
            match op {
                Op::Boss => {
                    number(ui, "拉伸距离", &mut self.cad.depth, 0.01);
                    number(ui, "起始标高", &mut self.cad.elevation, -1e7);
                    ui.checkbox(&mut self.cad.model.midpoint, crate::localize::tr(ui.ctx(),"中面拉伸（对称）"));
                    if !self.cad.model.midpoint {
                        ui.checkbox(&mut self.cad.reverse, crate::localize::tr(ui.ctx(),"反向拉伸"));
                    }
                }
                Op::Revolve => {
                    ui.small(crate::localize::tr(ui.ctx(),"旋转 · 32层近似"));
                    number(ui, "左侧轴距", &mut self.cad.size, 0.);
                    ui.add(
                        egui::Slider::new(&mut self.cad.model.angle, 1.0..=360.0).text(crate::localize::tr(ui.ctx(),"角度 °")),
                    );
                    ui.checkbox(&mut self.cad.reverse, crate::localize::tr(ui.ctx(),"反向旋转"));
                }
                Op::Sweep => {
                    ui.small(crate::localize::tr(ui.ctx(),"圆截面扫描 · 24层近似"));
                    number(ui, "直径", &mut self.cad.size, 0.01);
                }
                Op::Rib => {
                    number(ui, "筋宽", &mut self.cad.size, 0.01);
                    number(ui, "高度", &mut self.cad.depth, 0.01);
                }
                Op::Loft => {
                    ui.small(crate::localize::tr(ui.ctx(),"双闭合截面 · 32层近似"));
                    number(ui, "截面间距", &mut self.cad.depth, 0.01);
                    ui.checkbox(&mut self.cad.reverse, crate::localize::tr(ui.ctx(),"互换底部和顶部截面"));
                }
                Op::Mirror | Op::Pattern | Op::CircularPattern | Op::RectangularPattern => self.cad.copy_controls(ui),
                Op::Split => { number(ui,"分割世界 Z 标高 mm",&mut self.cad.elevation,-1e7);ui.small(crate::localize::tr(ui.ctx(),"上部新ID · 待赋码")); }
                Op::Merge => {
                    let label=self.doc.entities.iter().find(|e|Some(e.id)==self.cad.model.merge_target).map_or("选择第二实体",|e|e.name.as_str());
                    egui::ComboBox::from_id_salt("cad_merge_target").selected_text(label).show_ui(ui,|ui|{
                        for e in &self.doc.entities { if Some(e.id)!=self.selected_id { ui.selectable_value(&mut self.cad.model.merge_target,Some(e.id),&e.name); } }
                    });
                    ui.small(crate::localize::tr(ui.ctx(),"合并须满足几何与业务一致性"));
                }
                Op::Subtract | Op::Intersect => {
                    ui.small(crate::localize::tr(ui.ctx(),if op==Op::Intersect{"保留两实体的真实交叠；目标保留ID与业务属性，消耗未赋码且无依赖第二草稿。"}else{"选定目标保留ID与业务属性；仅消耗未赋码、未绑定材料且无引用的草稿刀具体。"}));
                    if let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id){ui.label(format!("{} · {}",e.name,&e.id.to_string()[..8]));}
                    let label=self.doc.entities.iter().find(|e|Some(e.id)==self.cad.model.merge_target).map(|e|format!("{} · {}",e.name,&e.id.to_string()[..8])).unwrap_or_else(||crate::localize::tr(ui.ctx(),"选择草稿刀具体").into());
                    egui::ComboBox::from_id_salt("cad_subtract_tool").selected_text(label).show_ui(ui,|ui|{
                        for e in &self.doc.entities {if Some(e.id)!=self.selected_id{ui.selectable_value(&mut self.cad.model.merge_target,Some(e.id),format!("{} · {}",e.name,&e.id.to_string()[..8]));}}
                    });
                    ui.small(crate::localize::tr(ui.ctx(),if op==Op::Intersect{"实际连续层区间交集；空交、无变化、分离区域或未知几何不得确认。仅保留交叠实体。"}else{"三维实际层区间差集；无交集、完全切除、断开实体或未知几何不得确认。刀具不是新构件。"}));
                }
                Op::Hole | Op::Cut => {
                    let target=self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id).cloned();
                    if op == Op::Cut { ui.small(crate::localize::tr(ui.ctx(),"草图轮廓沿Z方向投影到选定目标端面；切深从端面起算，不从草图标高起算。")); }
                    ui.checkbox(&mut self.cad.reverse, crate::localize::tr(ui.ctx(),"从底面向上"));
                    if op == Op::Hole {
                        number(ui, "孔径 Ø", &mut self.cad.size, 0.01);
                        number(ui, "局部 X", &mut self.cad.hole.x, -1e7);
                        number(ui, "局部 Y", &mut self.cad.hole.y, -1e7);
                        ui.checkbox(&mut self.cad.model.counterbore, crate::localize::tr(ui.ctx(),"柱形沉孔"));
                        if self.cad.model.counterbore {
                            number(ui, "沉孔直径", &mut self.cad.model.bore_d, 0.01);
                            number(ui, "沉孔深度", &mut self.cad.model.bore_h, 0.01);
                        }
                    }
                    if ui.checkbox(&mut self.cad.through, crate::localize::tr(ui.ctx(),"完全贯穿")).changed()&&self.cad.through{self.cad.model.end_world_z=None;}
                    if !self.cad.through {
                        let mut absolute=self.cad.model.end_world_z.is_some();
                        if ui.checkbox(&mut absolute,crate::localize::tr(ui.ctx(),"到明确世界Z标高")).changed(){
                            self.cad.model.end_world_z=if absolute{target.as_ref().map(|e|mm(e.origin.z)+mm(e.dims.height)*0.5).or(Some(0.))}else{None};
                        }
                        if let Some(z)=&mut self.cad.model.end_world_z {
                            number(ui,"终止世界 Z mm",z,-1e7);
                            ui.small(crate::localize::tr(ui.ctx(),"绝对世界标高固定；从实际所选端面算有效切深。仅支持两端面之间的水平终止面，不是贯穿或任意曲面。"));
                            if let Some(e)=target.as_ref(){if let Ok(body)=inspection::editable_body(e){match self.cad.cut_depth(e,&body){Ok(depth)=>{ui.label(format!("{} {:.3} mm",crate::localize::tr(ui.ctx(),"实际有效切深"),depth));},Err(e)=>{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}}}}
                        }else{number(ui, "切深", &mut self.cad.depth, 0.01);}
                    }
                }
                _ => {
                    number(
                        ui,
                        match op {
                            Op::Draft => "拔模角 °（24 层近似）",
                            Op::Shell => "壁厚",
                            Op::Fillet => "竖边半径",
                            _ => "竖边倒角",
                        },
                        &mut self.cad.size,
                        0.01,
                    );
                }
            }
            if op == Op::Draft {
                ui.checkbox(&mut self.cad.reverse, crate::localize::tr(ui.ctx(),"向外拔模"));
            }
            if op == Op::Shell {
                ui.checkbox(&mut self.cad.reverse, crate::localize::tr(ui.ctx(),"底面开口"));
            }
            if matches!(op, Op::Boss | Op::Cut) {
                if let Ok(regions) = self.cad.profile() {
                    if regions.0.len() > 1 {
                        egui::ComboBox::from_id_salt("cad_region")
                            .selected_text(
                                self.cad
                                    .region_index
                                    .map_or("全部闭合区域".to_string(), |i| {
                                        format!("区域 {}", i + 1)
                                    }),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.cad.region_index,
                                    None,
                                    "全部闭合区域",
                                );
                                for (i, area) in regions.0.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.cad.region_index,
                                        Some(i),
                                        format!("{} · {:.2} mm²", i + 1, area.unsigned_area()),
                                    );
                                }
                            });
                    }
                }
            }
            if op == Op::Boss && self.cad.model.merge {
                if let Some(target) = self
                    .doc
                    .entities
                    .iter()
                    .find(|e| Some(e.id) == self.selected_id)
                {
                    if crate::icons::action_button(ui,crate::icons::SwIcon::RefPlane,"起点设为目标顶面",true,false).clicked() {
                        self.cad.elevation = mm(target.origin.z) + mm(target.dims.height);
                    }
                }
            }
            if !matches!(op,Op::CircularPattern|Op::RectangularPattern|Op::Subtract|Op::Intersect) && crate::icons::action_button(ui,crate::icons::SwIcon::Undo,"取消特征预览并返回编辑草图",true,false).clicked() {
                self.discard_feature();
                self.cad_open(Pick);
                return;
            }
            let target = self
                .doc
                .entities
                .iter()
                .find(|e| Some(e.id) == self.selected_id);
            let feature_input=if !adds_body&&!matches!(op,Op::Split|Op::Merge|Op::Subtract|Op::Intersect){target.cloned()}else{None};
            if self.cad.model.feature_preview_input!=feature_input{self.cad.preview_key=None;}
            let difference_inputs=if matches!(op,Op::Subtract|Op::Intersect) {target.zip(self.doc.entities.iter().find(|e|Some(e.id)==self.cad.model.merge_target)).map(|(a,b)|[a.clone(),b.clone()])}else{None};
            if matches!(op,Op::Subtract|Op::Intersect)&&self.cad.model.difference_preview_inputs!=difference_inputs {self.cad.preview_key=None;}
            let key=self.cad.feature_preview_key(self.selected_id,self.doc.revision);
            let preview_ready_before=self.cad.preview_key==Some(key)&&self.cad.preview.is_some();
            if self.cad.preview_key != Some(key) || self.cad.preview.is_none() {
                self.cad.model.copies.clear();
                let result = if matches!(op,Op::Split|Op::Merge|Op::Subtract|Op::Intersect){
                    let secondary=self.doc.entities.iter().find(|e|Some(e.id)==self.cad.model.merge_target);
                    self.body_transaction_preview(target,secondary).map(|mut outputs|{let first=outputs.remove(0);self.cad.model.copies=outputs;first})
                } else if op.copies() {
                    self.cad.copies(target).map(|mut copies| {
                        let first = copies.remove(0);
                        self.cad.model.copies = copies;
                        first
                    })
                } else {
                    self.cad.operation(target)
                };
                match result {
                    Ok(e) => {
                        self.cad.preview_key = Some(key);
                        self.cad.preview_error = None;
                        self.cad.preview = Some(e);
                        self.cad.model.difference_preview_inputs=difference_inputs;
                        self.cad.model.feature_preview_input=feature_input;
                        self.vp.fit_next = true;
                    }
                    Err(err) => {
                        ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),err));
                        self.cad.preview_error = Some(err.into());
                        self.cad.preview_key = None;
                        self.cad.preview = None;
                        self.cad.model.difference_preview_inputs=None;
                        self.cad.model.feature_preview_input=None;
                    }
                }
            }
            if let Some(e) = &mut self.cad.preview {
                let m = &self.cad.model;
                if adds_body {
                    e.name = if m.name.trim().is_empty() {
                        format!("{} · {} mm", op.title(), e.dims.height.to_decimal_mm())
                    } else {
                        m.name.trim().into()
                    };
                    e.storey = m.level.trim().into();
                    e.assembly_group = m.group.trim().into();
                    e.category = m.category.unwrap_or(EntityCategory::SketchExtrusion);
                    e.property_id = m.material.clone();
                }
                if op==Op::Split {
                    let before=target.map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    let lower=eng_qto::measure_entity_exact(e).net_volume_m3;
                    let upper=m.copies.first().map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("原实体  {before:.9} m³")));
                    ui.colored_label(SW_OK,crate::localize::tr_message(ui.ctx(),format!("下部  {lower:.9} m³ · 保留原ID")));
                    ui.colored_label(SW_OK,crate::localize::tr_message(ui.ctx(),format!("上部  {upper:.9} m³ · 新ID")));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("总量  {:.9} m³ · 差值 {:.9}",lower+upper,lower+upper-before)));
                    ui.small(crate::localize::tr(ui.ctx(),"新上部是草稿，正式清单须完成PBS/CBS赋码。"));
                }
                if op==Op::Merge {
                    let v1=target.map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    let v2=self.doc.entities.iter().find(|v|Some(v.id)==m.merge_target).map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    let union=eng_qto::measure_entity_exact(e).net_volume_m3;
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("两件净量合计  {:.9} m³",v1+v2)));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("扣除交叠  {:.9} m³",v1+v2-union)));
                    ui.colored_label(SW_OK,crate::localize::tr_message(ui.ctx(),format!("并集净量  {union:.9} m³ · 保留第一实体ID")));
                }
                if op==Op::Subtract {
                    let before=target.map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    let after=eng_qto::measure_entity_exact(e).net_volume_m3;
                    let tool=self.doc.entities.iter().find(|v|Some(v.id)==m.merge_target).map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("目标原净量 {before:.9} m³")));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("刀具体净量 {tool:.9} m³")));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("真实交集扣除 {:.9} m³",before-after)));
                    ui.colored_label(SW_OK,crate::localize::tr_message(ui.ctx(),format!("差集剩余净量 {after:.9} m³")));
                    ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"确认后删除草稿刀具体，历史输入快照保留。取消则两实体不变。"));
                }
                if op==Op::Intersect {
                    let before=target.map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    let after=eng_qto::measure_entity_exact(e).net_volume_m3;
                    let tool=self.doc.entities.iter().find(|v|Some(v.id)==m.merge_target).map(|v|eng_qto::measure_entity_exact(v).net_volume_m3).unwrap_or_default();
                    ui.label(crate::localize::tr(ui.ctx(),"目标原净量"));ui.label(format!("{before:.9} m³"));
                    ui.label(crate::localize::tr(ui.ctx(),"第二实体净量"));ui.label(format!("{tool:.9} m³"));
                    ui.label(crate::localize::tr(ui.ctx(),"目标移除净量"));ui.label(format!("{:.9} m³",before-after));
                    ui.colored_label(SW_OK,format!("{} {after:.9} m³",crate::localize::tr(ui.ctx(),"交集保留净量")));
                    ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"确认后只保留真实交集，第二草稿被消耗；取消两实体不变。"));
                }
                if matches!(op,Op::CircularPattern|Op::RectangularPattern) {
                    let source_volume=target.map(|t|eng_qto::measure_entity_exact(t).net_volume_m3).unwrap_or_default();
                    let copies_volume=eng_qto::measure_entity_exact(e).net_volume_m3+m.copies.iter().map(|t|eng_qto::measure_entity_exact(t).net_volume_m3).sum::<rust_decimal::Decimal>();
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("原件净量 {source_volume:.9} m³")));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("副本净量合计 {copies_volume:.9} m³")));
                    ui.small(crate::localize::tr(ui.ctx(),"仅检查阵列成员相交，不含全模型碰撞。"));
                }
                if op.copies() {
                    ui.colored_label(SW_OK, crate::localize::tr_message(ui.ctx(),format!("新增 {} 件", 1 + m.copies.len())));
                }
                if let Some(volume) = e.property_overrides.get("cad.volume_m3") {
                    ui.colored_label(SW_OK, crate::localize::tr_message(ui.ctx(),format!("单件体积 {volume} m³")));
                }
            }
            let keys = !ui.ctx().wants_keyboard_input();
            if crate::icons::action_button(ui,SwIcon::CheckOk,if op==Op::Subtract{"确认差集并消耗刀具体"}else if op==Op::Intersect{"确认交集并消耗第二草稿"}else{"✓ 确认特征  Enter"},preview_ready_before&&self.cad.preview.is_some(),false)
                .clicked()
                || keys && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                if !preview_ready_before && self.cad.preview.is_some(){self.notify("参数或输入已更新；请先查看新预览，再确认特征",true);}
                else if let Err(e)=self.confirm_model_feature(key) { self.notify(e,true); }
            }
            if crate::icons::action_button(ui,SwIcon::ClearX,"取消  Esc",true,false).clicked()
                || keys && ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.discard_feature();
                self.left_tab = LeftTab::FeaturePbs;
            }
        }
        if !self.cad.message.is_empty() {
            ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),&self.cad.message));
        }
    }
    pub(super) fn pending_sketch_edit(&self) -> bool {
        self.cad.editing && (self.cad.global_draft.is_some()||self.cad.pending_edit.is_some()
            || (self.cad.tool != Line && !self.cad.points.is_empty()) || self.cad.drag.is_some())
    }
    pub(super) fn unconfirmed_feature(&self) -> bool {
        self.cad.op != Op::None || self.cad.model.rebuild.is_some() || self.cad.part_draft.is_some()
    }
    pub(super) fn cad_active(&self) -> bool {
        self.cad.editing || self.unconfirmed_feature()
    }
    pub(super) fn cad_canvas(&mut self, ui: &mut Ui) -> bool {
        if !self.cad.editing {
            return false;
        }
        let e = self
            .doc
            .entities
            .iter()
            .find(|e| Some(e.id) == self.selected_id);
        self.cad.canvas(ui, e, self.snap_grid, self.osnap_enabled, (self.ortho_mode,self.polar_tracking));
        true
    }
    pub(super) fn cad_preview(&self) -> Option<&EngineeringEntity> {
        if self.cad.model.rebuild.is_some(){return self.model_rebuild_preview_entity();}
        if let Some(d)=&self.cad.part_draft{return d.preview.as_ref();}
        self.cad.preview.as_ref().filter(|_| {
            self.cad
                .preview_key
                .as_ref()
                .is_some_and(|k| *k == self.cad.feature_preview_key(self.selected_id,self.doc.revision))
        })
    }

}

impl EngCraftDesktopApp {
    pub(super) fn start_cad_sketch(&mut self) {
        if self.sketch_storage_ok() { self.cad.start(Pick); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 0.00001 * b.abs().max(1.), "{a} != {b}");
    }
    fn make(kind: Tool, coords: &[(f64, f64)]) -> Curve {
        Curve::new(kind, coords.iter().map(|&(x, y)| p(x, y)).collect())
    }
    fn base() -> Cad {
        let mut cad = Cad::default();
        cad.op = Op::Boss;
        cad.depth = 100.;
        cad.drawing.curves = vec![make(Rect, &[(20., 10.), (220., 110.)])];
        cad
    }
    #[test]
    fn concave_extrude_blind_and_through_cut_roundtrip() {
        let mut cad = base();
        let chain = [
            (0., 0.),
            (200., 0.),
            (200., 100.),
            (100., 100.),
            (100., 200.),
            (0., 200.),
            (0., 0.),
        ];
        cad.drawing.curves = chain.windows(2).map(|w| make(Line, w)).collect();
        let solid = cad.operation(None).unwrap();
        close(Body::load(&solid).unwrap().volume(), 3e6);
        cad.op = Op::Cut;
        cad.through = false;
        cad.depth = 60.;
        cad.drawing.curves = vec![make(Rect, &[(10., 10.), (30., 40.)])];
        let blind = cad.operation(Some(&solid)).unwrap();
        close(Body::load(&blind).unwrap().volume(), 2964000.);
        cad.through = true;
        let cut = cad.operation(Some(&blind)).unwrap();
        close(Body::load(&cut).unwrap().volume(), 2940000.);
        let mut doc = seed::build_seed_project();
        doc.entities.push(cut);
        cad.drawing.curves[0].dim = true;
        cad.drawing.curves[0].rule = Rule::Fixed;
        cad.finish(&mut doc);
        let (_, doc) = unpack_ecp_bundle(&pack_ecp_bundle(&doc).unwrap()).unwrap();
        let restored = doc.entities.last().unwrap();
        close(Body::load(restored).unwrap().volume(), 2940000.);
        assert_eq!(
            eng_qto::measure_entity_exact(restored).net_volume_m3,
            dec!(0.00294)
        );
        cad.restore(&doc);
        assert_eq!(cad.drawing.curves[0].rule, Rule::Fixed);
        assert!(cad.drawing.curves[0].dim);
    }
    #[test]
    fn arcs_holes_disjoint_loops_and_invalid_geometry() {
        let arc = make(Arc, &[(0., 0.), (50., 50.), (100., 0.)]);
        let chord = make(Line, &[(0., 0.), (100., 0.)]);
        let a = region(&[arc.clone(), chord]).unwrap().unsigned_area();
        assert!((a - PI * 1250.).abs() < 2.);
        assert!(region(&[arc]).is_err());
        assert!(region(&[make(
            Path,
            &[(0., 0.), (10., 10.), (10., 0.), (0., 10.), (0., 0.)]
        )])
        .is_err());
        let mut cad = base();
        cad.drawing
            .curves
            .push(make(Circle, &[(70., 60.), (80., 60.)]));
        cad.drawing
            .curves
            .push(make(Rect, &[(500., 500.), (510., 510.)]));
        let a = cad.profile().unwrap();
        assert_eq!(a.0.len(), 2);
        assert!((a.unsigned_area() - 20100. + 100. * PI).abs() < 0.2);
        let e = cad.operation(None).unwrap();
        cad.op = Op::Cut;
        cad.drawing.curves = vec![make(Circle, &[(-20., 0.), (-15., 0.)])];
        assert!(cad.operation(Some(&e)).is_err());
    }
    #[test]
    fn all_feature_operations_modify_geometry() {
        let mut cad = base();
        let e = cad.operation(None).unwrap();
        cad.hole = p(100., 50.);
        cad.size = 5.;
        for op in [Op::Hole, Op::Shell, Op::Fillet, Op::Chamfer, Op::Draft] {
            cad.op = op;
            let b = Body::load(&cad.operation(Some(&e)).unwrap()).unwrap();
            assert!(b.volume() > 0. && b.volume() < 2e6, "{}", op.title());
            if op == Op::Shell {
                close(b.volume(), 2e6 - 190. * 90. * 95.);
            }
            if op == Op::Chamfer {
                close(b.volume(), 1995000.);
            }
        }
    }
    #[test]
    fn constraints_recompute_after_dimension_change() {
        let mut cs = vec![
            make(Line, &[(0., 0.), (3., 4.)]),
            make(Line, &[(10., 10.), (16., 10.)]),
        ];
        cs[1].reference = Some(0);
        for rule in [
            Rule::Horizontal,
            Rule::Vertical,
            Rule::Perp,
            Rule::Parallel,
            Rule::Coincident,
            Rule::Equal,
        ] {
            cs[1].rule = rule;
            if matches!(rule, Rule::Perp | Rule::Parallel | Rule::Coincident | Rule::Equal) {
                // The UI explicitly selects a new reference when changing rule type.
                cs[1].reference = Some(0);
                cs[1].reference_id = Some(cs[0].id);
            }
            cs[0].resize(30.);
            solve(&mut cs).unwrap();
            let v = cs[1].pts[1] - cs[1].pts[0];
            match rule {
                Rule::Horizontal => close(v.y, 0.),
                Rule::Vertical => close(v.x, 0.),
                Rule::Perp => close(3. * v.x + 4. * v.y, 0.),
                Rule::Parallel => close(3. * v.y - 4. * v.x, 0.),
                Rule::Coincident => assert_eq!(cs[1].pts[0], cs[0].pts[1]),
                Rule::Equal => close(len(v), 30.),
                _ => {}
            }
        }
        let mut circles = vec![
            make(Circle, &[(0., 0.), (50., 0.)]),
            make(Circle, &[(10., 10.), (20., 10.)]),
        ];
        circles[1].rule = Rule::Concentric;
        circles[1].reference = Some(0);
        solve(&mut circles).unwrap();
        assert_eq!(circles[0].pts[0], circles[1].pts[0]);
        close(circles[1].measure(), 20.);
    }
    #[test]
    fn sketch_edit_commands_and_undo() {
        let mut c = base();
        c.selected = Some(0);
        c.size = 5.;
        for name in ["镜像实体", "草图阵列", "等距实体", "草图圆角", "草图倒角"]
        {
            c.selected = Some(0);
            c.modify(name).unwrap();
            let diff = c.profile().unwrap().unsigned_area();
            assert_ne!(diff, 20000.);
            c.history(false);
            close(c.profile().unwrap().unsigned_area(), 20000.);
            c.history(true);
            close(c.profile().unwrap().unsigned_area(), diff);
            c.history(false);
        }
        c.drawing.curves.push(make(Line, &[(0., 40.), (250., 40.)]));
        c.trim(1, p(100., 40.)).unwrap();
        assert_eq!(c.drawing.curves.len(), 3);
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;
    use egui::{Context, Event, Pos2, RawInput};
    fn frame(c: &mut Cad, ctx: &Context, events: Vec<Event>) {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(720., 540.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::none())
                    .show(ctx, |ui| c.canvas(ui, None, true, true, (false,false)));
            },
        );
    }
    fn click(c: &mut Cad, ctx: &Context, x: f32, y: f32) {
        let pos = egui::pos2(x, y);
        frame(c, ctx, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                c,
                ctx,
                vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
    }
    #[test]
    fn mouse_draws_all_sketch_primitives() {
        for tool in [Line, Rect, Center, Circle, Circle3, Ellipse, Arc, Slot, ArcSlot, Poly, Spline, Text, RefPoint] {
            let mut c = Cad::default();
            c.start(tool);
            c.zoom = 1.;
            let ctx = Context::default();
            frame(&mut c, &ctx, vec![]);
            for &(x, y) in &[(200., 200.), (320., 300.), (400., 200.), (400., 220.)][..tool.count()] {
                click(&mut c, &ctx, x, y);
            }
            assert_eq!(c.drawing.curves.len(), 1, "{tool:?}");
            assert_eq!(c.drawing.curves[0].kind, if tool == Circle3 { Circle } else { tool });
            if !matches!(tool,Text|RefPoint) {
                c.start(Dim);
                click(&mut c, &ctx, 200., 200.);
                assert!(c.drawing.curves[0].dim, "{tool:?}");
            }
        }
    }
    #[test]
    fn mouse_snaps_new_line_to_independent_reference_point() {
        let mut c=Cad::default();c.start(RefPoint);c.zoom=1.;let ctx=Context::default();
        frame(&mut c,&ctx,vec![]);click(&mut c,&ctx,200.,200.);let reference=c.drawing.curves[0].pts[0];
        c.start(Line);click(&mut c,&ctx,204.,203.);click(&mut c,&ctx,320.,250.);
        assert_eq!(c.drawing.curves.len(),2);assert_eq!(c.drawing.curves[1].pts[0],reference);
    }
    #[test]
    fn resized_edges_remain_connected_and_cancel_restores_previous_drawing() {
        let mut app = EngCraftDesktopApp::initial();
        app.cad_open(Line);
        for q in [
            p(0., 0.),
            p(100., 0.),
            p(100., 100.),
            p(0., 100.),
            p(0., 0.),
        ] {
            app.cad.place(q).unwrap();
        }
        let mut d = app.cad.drawing.clone();
        d.curves[0].resize(120.);
        app.cad.change(d).unwrap();
        assert!((app.cad.profile().unwrap().unsigned_area() - 11000.).abs() < 0.001);
        let rev = app.doc.revision;
        let snap = app.export_snapshot();
        assert_eq!(snap.cad_sketch, app.doc.cad_sketch);
        assert!(app.sketch_has_draft());
        app.navigate(ModuleId::Features);
        assert_eq!(app.active_module, ModuleId::Sketch);
        app.cad_feature(Op::Boss);
        assert!(app.cad.op == Op::None);
        assert_eq!(app.doc.revision, rev);
        app.apply_sketch();
        assert_eq!(app.doc.revision, rev + 1);
        assert!(!app.export_snapshot().cad_sketch.is_null());
        let (_, reopened) = unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();
        assert_eq!(reopened.revision, rev + 1);
        assert_eq!(reopened.cad_sketch, app.doc.cad_sketch);
        assert!(!app.sketch_has_draft());
        app.apply_sketch();
        assert_eq!(app.doc.revision, rev + 1);
        app.cad_leave();
        app.cad_open(Circle);
        assert!(app.cad.saved == app.cad.drawing);
    }
}

impl Op {
    fn new_body(self) -> bool {
        matches!(
            self,
            Op::Boss | Op::Revolve | Op::Loft | Op::Sweep | Op::Rib
        )
    }
}
fn layered(height: f64, sections: usize, shape: impl Fn(f64) -> Res<Region>) -> Res<Body> {
    let mut layers: Vec<Layer> = vec![];
    for i in 0..sections {
        let lo = height * i as f64 / sections as f64;
        let hi = height * (i + 1) as f64 / sections as f64;
        let area = shape((i as f64 + 0.5) / sections as f64)?;
        if area.unsigned_area() < 1e-8 || !area.is_valid() {
            return Err("截面退化或自交，无法创建实体");
        }
        if let Some(last) = layers.last_mut() {
            if last.area == area {
                last.hi = hi;
                continue;
            }
        }
        layers.push(Layer { lo, hi, area });
    }
    Ok(Body(layers))
}
fn resample(poly: &Polygon) -> Vec<P> {
    let mut pts = poly.exterior().0.clone();
    pts.pop();
    if poly.signed_area() < 0. {
        pts.reverse();
    }
    let mid = poly.bounding_rect().unwrap().center();
    let angle = |q: &P| (q.y - mid.y).atan2(q.x - mid.x).abs();
    let idx = pts
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| angle(a).total_cmp(&angle(b)))
        .unwrap()
        .0;
    pts.rotate_left(idx);
    pts.push(pts[0]);
    let length: f64 = pts.windows(2).map(|w| len(w[1] - w[0])).sum();
    (0..96)
        .map(|i| {
            let mut dist = length * i as f64 / 96.;
            for w in pts.windows(2) {
                let n = len(w[1] - w[0]);
                if dist <= n {
                    return w[0] + unit(w[1] - w[0]) * dist;
                }
                dist -= n;
            }
            pts[0]
        })
        .collect()
}
impl Cad {
    fn build_sections(&self) -> Res<Body> {
        let curves: Vec<_> = self
            .drawing
            .curves
            .iter()
            .filter(|c| !c.construction && !matches!(c.kind,Text|RefPoint))
            .collect();
        match self.op {
            Op::Rib | Op::Sweep => {
                if curves.is_empty() {
                    return Err("请先在草图中绘制扫描路径");
                }
                let paths = curves
                    .iter()
                    .map(|c| c.sample().map(LineString))
                    .collect::<Res<Vec<_>>>()?;
                let path = geo::MultiLineString(paths);
                let r = self.size / 2.;
                if self.op == Op::Rib {
                    return Ok(Body::solid(path.buffer(r), self.depth));
                }
                layered(self.size, 24, |t| {
                    Ok(path.buffer(r * (1. - (2. * t - 1.).powi(2)).sqrt()))
                })
            }
            Op::Loft => {
                if curves.len() != 2 {
                    return Err("放样需要两个独立的闭合图元，例如矩形和圆");
                }
                let section = |c: &Curve| -> Res<Vec<P>> {
                    let a = region(std::slice::from_ref(c))?;
                    Ok(resample(&a.0[0]))
                };
                let a = section(curves[self.reverse as usize])?;
                let b = section(curves[(!self.reverse) as usize])?;
                layered(self.depth, 32, |t| {
                    let pts = a
                        .iter()
                        .zip(&b)
                        .map(|(x, y)| *x * (1. - t) + *y * t)
                        .collect::<Vec<_>>();
                    Ok(MultiPolygon(vec![Polygon::new(LineString(pts), vec![])]))
                })
            }
            Op::Revolve => {
                let area = self.profile()?;
                let bounds = area.bounding_rect().unwrap();
                let axis = bounds.min().x - self.size;
                let center = p(axis, bounds.center().y);
                let height = bounds.height();
                layered(height, 32, |t| {
                    let y = bounds.min().y + t * height;
                    let mut hits = vec![];
                    for poly in &area.0 {
                        for line in rings(poly) {
                            for w in line.0.windows(2) {
                                let (a, b) = (w[0], w[1]);
                                if (a.y > y) != (b.y > y) {
                                    hits.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y) - axis);
                                }
                            }
                        }
                    }
                    hits.sort_by(f64::total_cmp);
                    let mut result = vec![];
                    for pair in hits.chunks_exact(2) {
                        if pair[1] - pair[0] < 1e-6 {
                            continue;
                        }
                        if self.model.angle < 360. {
                            let span =
                                self.model.angle.to_radians() * if self.reverse { -1. } else { 1. };
                            let n = ((self.model.angle / 360. * 96.).ceil() as usize).max(3);
                            let mut pts = circle(center, pair[1], 0., span, n);
                            if pair[0] > 1e-6 {
                                pts.extend(circle(center, pair[0], span, -span, n));
                            } else {
                                pts.push(center);
                            }
                            pts.push(pts[0]);
                            result.push(Polygon::new(LineString(pts), vec![]));
                            continue;
                        }
                        let ring = |r| {
                            let mut pts = circle(center, r, 0., TAU, 96);
                            pts[96] = pts[0];
                            LineString(pts)
                        };
                        let holes = if pair[0] > 1e-6 {
                            vec![ring(pair[0])]
                        } else {
                            vec![]
                        };
                        result.push(Polygon::new(ring(pair[1]), holes));
                    }
                    Ok(MultiPolygon(result))
                })
            }
            _ => Err("未选择截面特征"),
        }
    }
}
#[cfg(test)]
mod section_tests {
    use super::*;
    #[test]
    fn loft_revolve_rib_and_sweep_use_sketch_dimensions() {
        let mut c = Cad::default();
        c.depth = 30.;
        c.size = 0.;
        c.op = Op::Revolve;
        c.drawing
            .curves
            .push(Curve::new(Rect, vec![p(0., 0.), p(10., 20.)]));
        let rev = c.operation(None).unwrap();
        assert!((Body::load(&rev).unwrap().volume() - PI * 100. * 20.).abs() < 6.);
        c.drawing
            .curves
            .push(Curve::new(Circle, vec![p(5., 10.), p(15., 10.)]));
        c.op = Op::Loft;
        let loft = c.operation(None).unwrap();
        let b = Body::load(&loft).unwrap();
        assert_eq!(b.0.len(), 32);
        assert!(b.volume() > 6000. && b.volume() < 9500.);
        c.drawing.curves = vec![Curve::new(Line, vec![p(0., 0.), p(100., 0.)])];
        c.size = 10.;
        c.op = Op::Rib;
        let rib = c.operation(None).unwrap();
        assert_eq!(mm(rib.dims.height), 30.);
        c.op = Op::Sweep;
        let sweep = c.operation(None).unwrap();
        assert_eq!(mm(sweep.dims.height), 10.);
        assert!(Body::load(&sweep).unwrap().volume() > 7500.);
    }
}

#[cfg(test)]
mod feature_ui_tests {
    use super::*;
    #[test]
    fn preview_confirm_cut_cancel_and_apply() {
        let ctx = egui::Context::default();
        let mut app = EngCraftDesktopApp::initial();
        let before = app.doc.entities.len();
        let draw = |app: &mut EngCraftDesktopApp, key: Option<egui::Key>| {
            let mut input = egui::RawInput::default();
            if let Some(key) = key {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    })
                }
            }
            let _ = ctx.run(input, |ctx| {
                egui::SidePanel::left("test").show(ctx, |ui| app.cad_panel(ui));
                if let Some(e) = app.cad_preview() {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(paint(
                            e,
                            ui.painter(),
                            |x, y, z| (egui::pos2(x + y, y - z), x - y - z),
                            [0.; 3],
                            1000.,
                            SW_BLUE,
                            false
                        ));
                    });
                }
            });
        };
        app.cad_open(Rect);
        app.cad.place(p(0., 0.)).unwrap();
        app.cad.place(p(500., 500.)).unwrap();
        app.apply_sketch();
        app.cad_feature(Op::Boss);
        draw(&mut app, None);
        assert_eq!(app.doc.entities.len(), before);
        assert!(app.cad.preview.is_some());
        draw(&mut app, Some(egui::Key::Enter));
        assert_eq!(app.doc.entities.len(), before + 1);
        // Independent cutter sketch keeps the committed extrusion source current.
        app.new_working_sketch();
        app.cad_open(Circle);
        app.cad.drawing.curves.clear();
        app.cad.place(p(200., 200.)).unwrap();
        app.cad.place(p(300., 200.)).unwrap();
        app.apply_sketch();
        app.cad_feature(Op::Cut);
        draw(&mut app, None);
        assert!(app.cad.preview.is_some());
        draw(&mut app, Some(egui::Key::Escape));
        let volume = |app: &EngCraftDesktopApp| {
            Body::load(app.doc.entities.last().unwrap())
                .unwrap()
                .volume()
        };
        assert!((volume(&app) - 250000000.).abs() < 1.);
        app.cad_feature(Op::Cut);
        draw(&mut app, Some(egui::Key::Enter));
        assert!((volume(&app)-250000000.).abs()<1.);
        draw(&mut app,None);
        draw(&mut app, Some(egui::Key::Enter));
        assert!(volume(&app) < 220000000.);
        assert_eq!(app.doc.entities.len(), before + 1);
    }
}

pub(super) fn drawing_layers_exact(e:&EngineeringEntity)->Option<Vec<(f64,f64,geo::MultiPolygon<f64>)>>{
    if !e.property_overrides.contains_key(KEY){return None;}
    Some(Body::load(e).ok()?.0.into_iter().map(|l|(l.lo,l.hi,l.area)).collect())
}

pub(super) fn exchange_layers(e: &EngineeringEntity) -> Result<serde_json::Value, String> {
    if !e.property_overrides.contains_key(KEY) {
        return Ok(serde_json::Value::Null);
    }
    let body = Body::load(e)?;
    let layers: Vec<_> = body
        .0
        .iter()
        .map(|l| {
            let polys: Vec<_> = l
                .area
                .0
                .iter()
                .map(|poly| {
                    rings(poly)
                        .map(|r| r.0.iter().map(|pt| [pt.x, pt.y]).collect::<Vec<_>>())
                        .collect::<Vec<_>>()
                })
                .collect();
            (l.lo, l.hi, polys)
        })
        .collect();
    Ok(serde_json::json!(layers))
}

pub(super) fn load_dxf_profile(
    e: &mut EngineeringEntity,
    points: Vec<[f64; 2]>,
    holes: Vec<Vec<[f64; 2]>>,
    height: f64,
) -> Result<(), String> {
    let line =
        |pts: Vec<[f64; 2]>| LineString::new(pts.into_iter().map(|[x, y]| p(x, y)).collect());
    let poly = Polygon::new(line(points), holes.into_iter().map(line).collect());
    if !poly.is_valid() || poly.unsigned_area() < 0.0001 {
        return Err("DXF 轮廓自交或面积过小".into());
    }
    Body::solid(MultiPolygon(vec![poly]), height).store(e)?;
    Ok(())
}
pub(super) fn sketch_editing(self_app: &EngCraftDesktopApp) -> bool {
    self_app.cad.editing
}

#[test]
fn derived_snaps_match_geometry() {
    for (kind, points, expected) in [
        (
            Tool::Rect,
            vec![p(0., 0.), p(10., 6.)],
            vec![p(5., 3.), p(10., 0.), p(5., 6.)],
        ),
        (
            Tool::Circle,
            vec![p(2., 2.), p(5., 6.)],
            vec![p(2., 7.), p(-3., 2.)],
        ),
        (
            Tool::Arc,
            vec![p(5., 0.), p(3., 4.), p(-5., 0.)],
            vec![p(0., 0.), p(0., 5.)],
        ),
    ] {
        let c = Curve::new(kind, points);
        let mut hits = Vec::new();
        c.landmarks(&c.sample().unwrap(), |point, _| hits.push(point));
        assert!(expected
            .iter()
            .all(|target| hits.iter().any(|pt| near(*pt, *target))));
    }
}

#[cfg(test)]
mod sketch_acceptance {
    use super::*;
    #[test]
    fn all_22_sketch_ribbon_entries() {
        let mut a = EngCraftDesktopApp::initial();
        a.switch_module(ModuleId::Sketch);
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
        for (label, t) in [
            ("草图绘制", Pick),
            ("智能尺寸", Dim),
            ("直线", Line),
            ("矩形", Rect),
            ("中心矩形", Center),
            ("圆", Circle),
            ("圆弧", Arc),
            ("直槽口", Slot),
            ("多边形", Poly),
            ("样条曲线", Spline),
            ("文字", Text),
            ("参考点", RefPoint),
            ("剪裁实体", Trim),
            ("几何关系", Pick),
        ] {
            click(&mut a, label);
            assert!(a.cad.editing && a.cad.tool == t, "{label}");
        }
        for tool in [Circle3, Ellipse, ArcSlot] {
            click(&mut a, "高级曲线");
            click(&mut a, tool.title());
            assert_eq!(a.cad.tool, tool);
        }
        for name in ["草图圆角", "草图倒角", "等距实体", "镜像实体", "草图阵列"]
        {
            a.cad.drawing.curves = vec![Curve::new(Rect, vec![p(20., 10.), p(220., 110.)])];
            a.cad.selected = None;
            click(&mut a, name);
            assert_eq!(a.cad.pending_edit, Some(name));
            a.cad.selected = Some(0);
            a.cad.size = 5.;
            a.cad.modify(name).unwrap();
            assert!(a.cad.drawing.curves.len() > 1 || a.cad.drawing.curves[0].kind == Path);
        }
        a.cad.drawing.curves = vec![Curve::new(Line, vec![p(0., 0.), p(100., 0.)])];
        a.cad.selected = Some(0);
        click(&mut a, "延伸实体");
        assert_eq!(a.cad.pending_edit, Some("延伸实体"));
        a.cad.size = 50.;
        a.cad.modify("延伸实体").unwrap();
        click(&mut a, "分割实体");
        assert_eq!(a.cad.pending_edit, Some("分割实体"));
        a.cad.size = 60.;
        a.cad.modify("分割实体").unwrap();
        a.cad.pending_edit = None;
        assert_eq!(a.cad.drawing.curves.len(), 2);
        let rev = a.doc.revision;
        click(&mut a, "应用草图");
        assert_eq!(a.doc.revision, rev + 1);
        assert!(!a.sketch_has_draft());
        a.cad.drawing.curves.clear();
        a.selected_id = a
            .doc
            .entities
            .iter()
            .find(|e| inspection::verified_projection_body(e).is_ok())
            .map(|e| e.id);
        assert!(a.selected_id.is_some(),"seed must contain genuinely supported geometry");
        click(&mut a, "转换实体");
        assert!(!a.cad.drawing.curves.is_empty());
        click(&mut a, "DXF转3D");
        assert!(a.task_tab == TaskTab::Dxf);
        click(&mut a, "完成草图");
        assert_ne!(a.doc.workflow.steps[0], eng_bundle::StepStatus::Done);
        assert_eq!(a.active_module, ModuleId::Sketch);
        click(&mut a, "应用草图");
        click(&mut a, "完成草图");
        assert_eq!(a.doc.workflow.steps[0], eng_bundle::StepStatus::Done);
        assert!(a.active_module == ModuleId::Features);
        a.switch_module(ModuleId::Sketch);
        click(&mut a, "拉伸预览");
        assert!(a.cad.op == Op::Boss);
    }

    fn area(curve: &Curve) -> f64 {
        region(&[curve.clone()]).unwrap().unsigned_area()
    }
    fn relative_close(actual: f64, expected: f64, tolerance: f64) {
        assert!((actual - expected).abs() <= expected.abs() * tolerance, "{actual} vs {expected}");
    }
    #[test]
    fn three_point_circle_canonical_geometry_and_failure_are_atomic() {
        let mut cad = Cad::default();
        cad.start(Circle3);
        cad.place(p(50., 0.)).unwrap();
        cad.place(p(0., 50.)).unwrap();
        cad.place(p(-50., 0.)).unwrap();
        let curve = &cad.drawing.curves[0];
        assert_eq!(curve.kind, Circle);
        assert!(near(curve.pts[0], p(0., 0.)));
        relative_close(curve.measure(), 100., 1e-10);
        relative_close(area(curve), PI * 50_f64.powi(2), 0.0005);
        let before = cad.drawing.clone();
        cad.start(Circle3);
        cad.place(p(0., 0.)).unwrap();
        cad.place(p(50., 0.)).unwrap();
        assert!(cad.place(p(100., 0.)).is_err());
        assert!(cad.drawing == before);
        assert_eq!(cad.points.len(), 2);
        assert!(cad.place(p(50., 0.)).is_err());
        assert!(cad.drawing == before);
        cad.place(p(25., 25.)).unwrap();
        assert_eq!(cad.drawing.curves.len(), 2);
        cad.history(false);
        assert!(cad.drawing == before);
    }
    #[test]
    fn rotated_ellipse_dimensions_area_and_bundle_roundtrip() {
        let center = p(100., 200.);
        let u = p(0.6, 0.8);
        let mut c = Curve::new(Ellipse, vec![center, center + u * 80., center + u * 25. + rot(u) * 40.]);
        let mut cs = vec![c];
        solve(&mut cs).unwrap();
        c = cs.remove(0);
        assert!(near(c.pts[2], center + rot(u) * 40.));
        relative_close(c.measure(), 160., 1e-10);
        relative_close(area(&c), PI * 80. * 40., 0.0002);
        c.resize(200.);
        relative_close(len(c.pts[2] - center), 40., 1e-10);
        relative_close(area(&c), PI * 100. * 40., 0.0002);
        let mut cad = Cad::default();
        cad.drawing.curves = vec![c.clone()];
        let mut doc = seed::build_seed_project();
        cad.finish(&mut doc);
        let (_, reloaded) = unpack_ecp_bundle(&pack_ecp_bundle(&doc).unwrap()).unwrap();
        cad.restore(&reloaded);
        assert!(cad.drawing.curves[0] == c);
        relative_close(area(&cad.drawing.curves[0]), PI * 100. * 40., 0.0002);
        let invalid = Curve::new(Ellipse, vec![center, center + u * 80., center + u * 40.]);
        assert!(invalid.sample().is_err());
    }
    #[test]
    fn curved_slot_quarter_arc_width_area_and_direction() {
        for sign in [1., -1.] {
            let end = p(0., sign * 100.);
            let diagonal = 100. / 2_f64.sqrt();
            let mut slot = Curve::new(ArcSlot, vec![p(100., 0.), p(diagonal, sign * diagonal), end, end + p(10., 0.)]);
            relative_close(slot.measure(), 100., 1e-10);
            relative_close(area(&slot), 20. * 100. * PI / 2. + PI * 100., 0.002);
            slot.resize(150.);
            relative_close(slot.measure(), 150., 1e-10);
            relative_close(len(slot.pts[3] - slot.pts[2]), 10., 1e-10);
            relative_close(area(&slot), 20. * 150. * PI / 2. + PI * 100., 0.002);
            slot.pts[3] = slot.pts[2] + p(150., 0.);
            assert!(slot.sample().is_err());
        }
        let near_full = Curve::new(ArcSlot, vec![p(100., 0.), p(-100., 0.), p(99.9, -4.47), p(109.9, -4.47)]);
        assert!(near_full.sample().is_err());
    }
    #[test]
    fn advanced_curve_profiles_extrude_and_measure_after_ecp_roundtrip() {
        let d = 100. / 2_f64.sqrt();
        let cases = [
            (Curve::new(Ellipse, vec![p(0., 0.), p(100., 0.), p(0., 40.)]), PI * 100. * 40.),
            (Curve::new(ArcSlot, vec![p(100., 0.), p(d, d), p(0., 100.), p(10., 100.)]), 20. * 100. * PI / 2. + PI * 100.),
        ];
        for (curve, analytic_area) in cases {
            let mut cad = Cad::default();
            cad.drawing.curves = vec![curve.clone()];
            cad.op = Op::Boss;
            cad.depth = 100.;
            let entity = cad.operation(None).unwrap();
            let expected_mm3 = analytic_area * 100.;
            relative_close(Body::load(&entity).unwrap().volume(), expected_mm3, 0.002);
            let mut doc = seed::build_seed_project();
            let id = entity.id;
            doc.entities.push(entity);
            cad.finish(&mut doc);
            let (_, restored) = unpack_ecp_bundle(&pack_ecp_bundle(&doc).unwrap()).unwrap();
            cad.restore(&restored);
            assert!(cad.drawing.curves[0] == curve);
            let restored_entity = restored.entities.iter().find(|e| e.id == id).unwrap();
            relative_close(Body::load(restored_entity).unwrap().volume(), expected_mm3, 0.002);
            let quantity = eng_qto::measure_entity_exact(restored_entity).net_volume_m3;
            let q: f64 = quantity.to_string().parse().unwrap();
            relative_close(q, expected_mm3 / 1e9, 0.002);
        }
    }
    #[test]
    fn solver_rejects_bad_handles_and_incompatible_reference_without_mutating_draft() {
        let mut c = Cad::default();
        let line = Curve::new(Line, vec![p(0., 0.), p(100., 0.)]);
        let mut second = Curve::new(Line, vec![p(0., 10.), p(10., 12.)]);
        second.rule = Rule::Parallel;
        second.reference = Some(0);
        c.drawing.curves = vec![line.clone()];
        c.append(second).unwrap();
        relative_close(c.drawing.curves[1].pts[1].y, 10., 1e-10);
        let before = c.drawing.clone();
        let mut bad = before.clone();
        bad.curves[0].pts.truncate(1);
        assert!(c.change(bad).is_err());
        assert!(c.drawing == before);
        let mut bad = before.clone();
        bad.curves[0] = Curve::new(Circle, vec![p(0., 0.), p(30., 0.)]);
        assert!(c.change(bad).is_err());
        assert!(c.drawing == before);
        let mut bad = before.clone();
        bad.curves[1].reference = Some(1);
        bad.curves[1].reference_id = Some(bad.curves[1].id);
        assert!(c.change(bad).is_err());
        assert!(c.drawing == before);
    }

    #[test]
    fn stable_ids_survive_deletion_reorder_undo_and_legacy_migration() {
        let mut cad = Cad::default();
        let a = Curve::new(Line, vec![p(0., 0.), p(50., 0.)]);
        let b = Curve::new(Line, vec![p(0., 20.), p(100., 20.)]);
        let mut c = Curve::new(Line, vec![p(0., 40.), p(20., 40.)]);
        c.rule = Rule::Equal;
        c.reference = Some(1);
        let (b_id, c_id) = (b.id, c.id);
        let mut d = cad.drawing.clone(); d.curves = vec![a, b, c];
        cad.change(d).unwrap();
        assert_eq!(cad.drawing.curves[2].reference_id, Some(b_id));
        assert_eq!(cad.drawing.curves[2].measure(), 100.);
        let mut reordered = cad.drawing.clone(); reordered.curves.swap(0, 1);
        cad.change(reordered).unwrap();
        assert_eq!(cad.drawing.curves[2].reference_id, Some(b_id));
        assert_eq!(cad.drawing.curves[2].reference, Some(0));
        assert_eq!(cad.drawing.curves[2].measure(), 100.);
        cad.history(false);
        cad.remove(0);
        assert_eq!(cad.drawing.curves[1].id, c_id);
        assert_eq!(cad.drawing.curves[1].reference, Some(0));
        assert_eq!(cad.drawing.curves[1].reference_id, Some(b_id));
        let before = cad.drawing.clone();
        cad.remove(0); // target still referenced; must reject, not bind to next object
        assert!(cad.drawing == before);
        let mut wrong_order = before.clone(); wrong_order.curves.swap(0, 1);
        assert!(cad.change(wrong_order).is_err());
        assert!(cad.drawing == before);
        cad.history(false);
        assert_eq!(cad.drawing.curves[2].id, c_id);
        cad.history(true);
        assert_eq!(cad.drawing.curves[1].reference_id, Some(b_id));
        let mut doc = seed::build_seed_project();
        cad.finish(&mut doc);
        let ids: Vec<_> = doc.sketches.iter().filter(|s| s.id.starts_with("profile-xy-")).map(|s| s.id.clone()).collect();
        let (_, reloaded) = unpack_ecp_bundle(&pack_ecp_bundle(&doc).unwrap()).unwrap();
        cad.restore(&reloaded);
        assert_eq!(cad.drawing.curves[1].reference_id, Some(b_id));
        cad.finish(&mut doc);
        assert_eq!(doc.sketches.iter().filter(|s| s.id.starts_with("profile-xy-")).map(|s| s.id.clone()).collect::<Vec<_>>(), ids);
        // Legacy document has only positional references. Migrate once, then persist UUIDs.
        let mut legacy = doc.cad_sketch.clone();
        legacy.as_object_mut().unwrap().remove("id");
        for c in legacy["curves"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("id"); c.as_object_mut().unwrap().remove("reference_id");
        }
        doc.cad_sketch = legacy;
        cad.restore(&doc);
        assert!(cad.needs_id_migration && !cad.drawing.id.is_nil());
        assert_eq!(cad.drawing.curves[1].reference_id, Some(cad.drawing.curves[0].id));
        cad.finish(&mut doc);
        cad.restore(&doc);
        assert!(!cad.needs_id_migration);
    }
    #[test]
    fn profile_area_rejects_branch_crossing_and_duplicate_boundaries() {
        let rect=|a,b| Curve::new(Rect,vec![a,b]);
        let outer=rect(p(0.,0.),p(100.,60.));
        let inner=rect(p(20.,20.),p(40.,40.));
        let disjoint=rect(p(200.,0.),p(210.,10.));
        assert!((region(&[outer.clone(),inner,disjoint]).unwrap().unsigned_area()-5700.).abs()<1e-8);
        assert!(region(&[outer.clone(),outer.clone()]).is_err());
        assert!(region(&[outer.clone(),rect(p(50.,30.),p(150.,70.))]).is_err());
        assert!(region(&[outer,rect(p(100.,0.),p(150.,60.))]).is_err());
        let branch=vec![Curve::new(Line,vec![p(0.,0.),p(10.,0.)]),Curve::new(Line,vec![p(10.,0.),p(0.,10.)]),Curve::new(Line,vec![p(10.,0.),p(20.,0.)]),Curve::new(Line,vec![p(0.,10.),p(0.,0.)])];
        assert!(region(&branch).is_err());
    }
    #[test]
    fn local_constraint_diagnostics_and_fixed_conflict_are_transactional() {
        let mut c = Cad::default();
        c.start(Line);
        c.place(p(0.,0.)).unwrap(); c.place(p(100.,0.)).unwrap();
        let mut d = c.drawing.clone(); d.curves[0].rule = Rule::Horizontal;
        c.change(d).unwrap();
        assert_eq!(local_freedom(&c.drawing.curves[0]), Some(3));
        c.selected = Some(0); c.bind_selected_dimension("150").unwrap();
        assert_eq!(local_freedom(&c.drawing.curves[0]), Some(2));
        assert_eq!(c.drawing.curves[0].measure(),150.);
        c.bind_selected_dimension("").unwrap();
        let mut d = c.drawing.clone(); d.curves[0].rule = Rule::Fixed; c.change(d).unwrap();
        assert_eq!(local_freedom(&c.drawing.curves[0]), Some(0));
        let before = c.drawing.clone();
        let mut bad = before.clone(); bad.curves[0].pts[1] = p(170.,0.);
        assert!(c.change(bad).is_err());
        assert!(c.drawing == before);
        assert!(c.bind_selected_dimension("200").is_err());
        assert!(c.drawing == before);
        let mut unlock = before.clone(); unlock.curves[0].rule = Rule::Free; c.change(unlock).unwrap();
        c.bind_selected_dimension("200").unwrap();
        assert_eq!(c.drawing.curves[0].measure(),200.);
    }
    #[test]
    fn explicit_navigation_cannot_commit_or_discard_unreviewed_work() {
        let mut app = EngCraftDesktopApp::initial();
        app.cad_open(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,60.)).unwrap();
        let rev=app.doc.revision; let saved=app.doc.cad_sketch.clone();
        let draft=app.cad.drawing.clone(); let workflow=app.doc.workflow.steps;
        app.switch_module(ModuleId::Features);
        app.mark_and_advance(eng_bundle::StepStatus::Done);
        app.mark_and_advance(eng_bundle::StepStatus::Skipped);
        app.cad_leave(); app.start_project(); app.open_project("invalid.ecp".into());
        assert_eq!(app.active_module,ModuleId::Sketch);
        assert_eq!(app.doc.workflow.steps,workflow);
        assert_eq!(app.doc.revision,rev); assert_eq!(app.doc.cad_sketch,saved);
        assert!(app.cad.drawing == draft && app.sketch_has_draft());
        app.apply_sketch(); assert_eq!(app.doc.revision,rev+1);
        app.cad_feature(Op::Boss); assert!(app.unconfirmed_feature());
        app.switch_module(ModuleId::Drawing2D); assert_eq!(app.active_module,ModuleId::Features);
        app.discard_feature(); app.switch_module(ModuleId::Drawing2D);
        assert_eq!(app.active_module,ModuleId::Drawing2D);
        app.cad_open(Pick); let mut second=app.cad.drawing.clone(); second.curves[0].resize(120.); app.cad.change(second).unwrap();
        app.discard_sketch(); assert_eq!(app.cad.drawing.curves[0].measure(),100.);
        assert!(!app.sketch_has_draft()); assert_eq!(app.doc.revision,rev+1);
    }
    #[test]
    fn projection_uses_actual_top_elevation_and_rejects_mixed_workplanes() {
        let mut app = EngCraftDesktopApp::initial(); app.cad_open(Rect);
        app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,60.)).unwrap();
        let mut d=app.cad.drawing.clone(); d.z=500.; app.cad.change(d).unwrap(); app.apply_sketch();
        app.cad_feature(Op::Boss); app.cad.depth=100.; let solid=app.cad.operation(None).unwrap();
        let mut project=Cad::default(); project.start(Pick);
        project.project_top_face(&solid).unwrap(); assert_eq!(project.drawing.z,600.);
        assert!((project.profile().unwrap().unsigned_area()-6000.).abs()<1e-6);
        let mut other=solid.clone(); other.origin.z=FixedLength::from_mm(700);
        let previous=project.drawing.clone(); assert!(project.project_top_face(&other).is_err());
        assert!(project.drawing == previous);
        project.history(false); assert!(project.drawing.curves.is_empty());
        project.history(true); assert_eq!(project.drawing.z,600.);
    }
    #[test]
    fn independent_reference_point_and_line_direction_preserve_engineering_area() {
        let mut c=Cad::default();c.start(Rect);c.place(p(0.,0.)).unwrap();c.place(p(100.,60.)).unwrap();
        c.start(RefPoint);c.place(p(20.,40.)).unwrap();let id=c.drawing.curves[1].id;
        assert_eq!(local_freedom(&c.drawing.curves[1]),Some(2));assert!(c.drawing.curves[1].construction);
        assert_eq!(c.profile().unwrap().unsigned_area(),6000.);c.selected=Some(1);c.size=10.;assert!(c.modify("等距实体").is_err());
        let mut changed=c.drawing.clone();changed.curves[1].rule=Rule::Fixed;c.change(changed).unwrap();
        let mut bad=c.drawing.clone();bad.curves[1].pts[0]=p(30.,40.);assert!(c.change(bad).is_err());
        assert_eq!(local_freedom(&c.drawing.curves[1]),Some(0));
        let mut doc=seed::build_seed_project();c.finish(&mut doc);let mut reopened=Cad::default();reopened.restore(&doc);
        assert_eq!(reopened.drawing.curves[1].id,id);assert_eq!(reopened.drawing.curves[1].pts[0],p(20.,40.));assert_eq!(reopened.profile().unwrap().unsigned_area(),6000.);
        assert_eq!(doc.sketches.iter().filter(|s|s.id.starts_with("profile-xy-")).count(),1);
        let mut line=Curve::new(Line,vec![p(10.,20.),p(110.,20.)]);line.set_line_angle(30.).unwrap();
        assert!((line.pts[1].x-(10.+50.*3_f64.sqrt())).abs()<1e-8);assert!((line.pts[1].y-70.).abs()<1e-8);assert!((line.measure()-100.).abs()<1e-8);
        line.rule=Rule::Horizontal;assert!(line.set_line_angle(45.).is_err());
    }
    #[test]
    fn rigid_xy_workplane_drives_global_geometry_projection_cut_and_export() {
        let mut app=EngCraftDesktopApp::initial(); app.cad_open(Rect);
        app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,60.)).unwrap();
        let mut d=app.cad.drawing.clone(); d.z=500.; d.frame=XYFrame{origin_x_mm:1000.,origin_y_mm:2000.,rotation_deg:90.};
        app.cad.change(d).unwrap(); app.apply_sketch(); let source=app.cad.drawing.id;
        let f=app.cad.drawing.frame; assert_eq!(f.to_world(p(100.,60.)),p(940.,2100.)); assert_eq!(f.to_local(p(940.,2100.)),p(100.,60.));
        let exported=app.doc.sketches.iter().find(|s|s.id.starts_with(&format!("profile-xy-{source}-"))).unwrap();
        assert!(exported.points.iter().any(|p|mm(p.x)==940. && mm(p.y)==2100.));
        assert_eq!(mm(exported.elevation),500.);
        let dxf=eng_interop::export_dxf_plan(&[],&[exported.clone()]).unwrap(); assert!(dxf.contains("10\n940\n20\n2100"));
        app.cad_feature(Op::Boss); app.cad.depth=100.;
        let solid=app.cad.operation(None).unwrap();
        assert_eq!(mm(solid.origin.x),940.); assert_eq!(mm(solid.origin.y),2000.); assert_eq!(mm(solid.origin.z),500.);
        assert_eq!(mm(solid.dims.length),60.); assert_eq!(mm(solid.dims.width),100.);
        assert_eq!(eng_qto::measure_entity_exact(&solid).net_volume_m3,dec!(0.0006));
        assert_eq!(serde_json::from_str::<XYFrame>(&solid.property_overrides["cad.source_sketch_xy_frame"]).unwrap(),f);
        let mut projection=Cad::default(); projection.start(Pick); projection.drawing.frame=f;
        projection.project_top_face(&solid).unwrap(); assert_eq!(projection.drawing.z,600.);
        let bounds=projection.profile().unwrap().bounding_rect().unwrap();
        assert!((bounds.min().x).abs()<1e-8 && (bounds.min().y).abs()<1e-8);
        assert!((bounds.max().x-100.).abs()<1e-8 && (bounds.max().y-60.).abs()<1e-8);
        assert!((projection.profile().unwrap().unsigned_area()-6000.).abs()<1e-6);
        let mut cutter=Cad::default(); cutter.drawing.frame=f;cutter.drawing.z=600.;cutter.op=Op::Cut;
        cutter.drawing.curves=vec![Curve::new(Rect,vec![p(20.,10.),p(40.,30.)])];
        let cut=cutter.operation(Some(&solid)).unwrap(); assert_eq!(eng_qto::measure_entity_exact(&cut).net_volume_m3,dec!(0.00056));
        let mut tilt=app.cad.drawing.clone(); tilt.frame.rotation_deg=361.; assert!(app.cad.change(tilt).is_err());
        let mut invalid=app.cad.drawing.clone(); invalid.frame.origin_x_mm=f64::NAN; assert!(app.cad.change(invalid).is_err());
        assert_eq!(app.cad.drawing.frame,f);
        // Non-cardinal yaw: rigid transform and exact-inverse engineering checks.
        app.cad.op=Op::None; app.cad_open(Pick); let mut next=app.cad.drawing.clone();next.frame.rotation_deg=30.;app.cad.change(next).unwrap();
        let f30=app.cad.drawing.frame;assert!(len(f30.to_local(f30.to_world(p(23.,-19.)))-p(23.,-19.))<1e-8);
        let old_rev=app.doc.revision;let old=app.export_snapshot();assert_eq!(old.cad_sketch["frame"]["rotation_deg"],90.);
        let recovery=app.recovery_snapshot();let recovered=Cad::from_recovery(&recovery,recovery.recovery_cad_draft.clone()).unwrap();assert_eq!(recovered.saved.frame,f);assert_eq!(recovered.drawing.frame,f30);
        app.apply_sketch();assert_eq!(app.doc.revision,old_rev+1);
        app.cad_feature(Op::Boss);app.cad.depth=100.;let rotated=app.cad.operation(None).unwrap();
        assert!((mm(rotated.origin.x)-970.).abs()<1e-6);assert!((mm(rotated.dims.length)-(50.*3_f64.sqrt()+30.)).abs()<1e-6);
        assert!((mm(rotated.dims.width)-(50.+30.*3_f64.sqrt())).abs()<1e-6);
        assert_eq!(eng_qto::measure_entity_exact(&rotated).net_volume_m3,dec!(0.0006));
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();let mut reopened=Cad::default();reopened.restore(&doc);assert_eq!(reopened.drawing.frame,f30);
    }
    #[test]
    fn rigid_transform_preserves_section_feature_volume_and_bounds() {
        for (op,curves,size,depth) in [
            (Op::Revolve,vec![Curve::new(Rect,vec![p(0.,0.),p(10.,20.)])],0.,30.),
            (Op::Loft,vec![Curve::new(Rect,vec![p(0.,0.),p(10.,20.)]),Curve::new(Circle,vec![p(5.,10.),p(15.,10.)])],0.,30.),
            (Op::Rib,vec![Curve::new(Line,vec![p(0.,0.),p(100.,0.)])],10.,30.),
            (Op::Sweep,vec![Curve::new(Line,vec![p(0.,0.),p(100.,0.)])],10.,30.),
        ] {
            let mut c=Cad::default();c.op=op;c.drawing.curves=curves;c.depth=depth;c.size=size;
            let base=c.operation(None).unwrap();c.drawing.frame=XYFrame{origin_x_mm:1000.,origin_y_mm:2000.,rotation_deg:90.};
            let turned=c.operation(None).unwrap();
            assert!((mm(turned.dims.length)-mm(base.dims.width)).abs()<1e-5);
            assert!((mm(turned.dims.width)-mm(base.dims.length)).abs()<1e-5);
            assert!((mm(turned.origin.x)-(1000.-mm(base.origin.y)-mm(base.dims.width))).abs()<1e-5);
            assert!((mm(turned.origin.y)-(2000.+mm(base.origin.x))).abs()<1e-5);
            let v=Body::load(&base).unwrap().volume();assert!((Body::load(&turned).unwrap().volume()-v).abs()/v<1e-6);
        }
    }
    #[test]
    fn entity_source_navigation_resolves_stable_sketch_not_current_index() {
        let mut app=EngCraftDesktopApp::initial();app.cad_open(Rect);app.cad.place(p(0.,0.)).unwrap();app.cad.place(p(100.,60.)).unwrap();app.apply_sketch();let a=app.cad.drawing.id;
        app.cad_feature(Op::Boss);let entity=app.cad.operation(None).unwrap();let eid=entity.id;app.doc.entities.push(entity);app.discard_feature();
        app.new_working_sketch();app.cad.start(Rect);app.cad.place(p(0.,0.)).unwrap();app.cad.place(p(200.,80.)).unwrap();app.apply_sketch();let b=app.cad.drawing.id;
        let rev=app.doc.revision;app.edit_entity_source_sketch(eid);assert_eq!(app.cad.drawing.id,a);assert_eq!(app.active_module,ModuleId::Sketch);assert_eq!(app.doc.revision,rev);
        app.select_committed_sketch(b);let mut invalid=app.doc.entities.iter().find(|e|e.id==eid).unwrap().clone();invalid.id=Uuid::new_v4();invalid.property_overrides.insert("cad.source_sketch_id".into(),Uuid::new_v4().to_string());let bad_id=invalid.id;app.doc.entities.push(invalid);
        app.edit_entity_source_sketch(bad_id);assert_eq!(app.cad.drawing.id,b);assert_eq!(app.doc.revision,rev);
    }
    #[test]
    fn separate_sketches_persist_and_drive_real_feature_commits() {
        let mut app = EngCraftDesktopApp::initial();
        let ctx = egui::Context::default(); install_solidworks_theme(&ctx);
        let draw = |app: &mut EngCraftDesktopApp, confirm: bool| {
            let mut input=egui::RawInput::default();
            if confirm { for pressed in [true,false] { input.events.push(egui::Event::Key { key:egui::Key::Enter, physical_key:None, pressed, repeat:false, modifiers:Default::default() }); } }
            let _=ctx.run(input,|ctx| {egui::SidePanel::left("model-01e").show(ctx,|ui|app.cad_panel(ui));});
        };
        // Applied A: 100x60 with scoped parameter at XY500.
        app.cad_open(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,60.)).unwrap();
        let mut a=app.cad.drawing.clone(); a.name="Foundation A".into(); a.z=500.; app.cad.change(a).unwrap();
        app.cad.set_sketch_parameter("width_mm","100").unwrap(); app.cad.bind_selected_dimension("width_mm").unwrap();
        app.apply_sketch(); let a_id=app.cad.drawing.id; let a_curve=app.cad.drawing.curves[0].id;
        app.cad_feature(Op::Boss); app.cad.depth=100.; draw(&mut app,false); let before=app.doc.entities.len(); draw(&mut app,true);
        assert_eq!(app.doc.entities.len(),before+1); let eid_a=app.doc.entities.last().unwrap().id;
        assert_eq!(eng_qto::measure_entity_exact(app.doc.entities.last().unwrap()).net_volume_m3,dec!(0.0006));
        // A new sketch remains uncommitted; A is not removed or made stale.
        app.new_working_sketch(); let b_id=app.cad.drawing.id; assert_ne!(a_id,b_id);
        assert!(app.cad.drawing.curves.is_empty()); assert!(app.cad.drawing.params.get("width_mm").is_none());
        app.select_committed_sketch(a_id); assert_eq!(app.cad.drawing.id,b_id);
        app.cad.start(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(200.,80.)).unwrap();
        let mut b=app.cad.drawing.clone(); b.name="Upper B".into(); b.z=800.; app.cad.change(b).unwrap();
        app.cad.set_sketch_parameter("width_mm","200").unwrap(); app.cad.bind_selected_dimension("width_mm").unwrap();
        app.apply_sketch(); assert_eq!(app.cad.archive.len(),1); assert_eq!(app.cad.archive[0].id,a_id);
        assert_ne!(app.cad.drawing.curves[0].id,a_curve);
        let a_entity=app.doc.entities.iter().find(|e|e.id==eid_a).unwrap();
        assert_eq!(a_entity.property_overrides["cad.source_sketch_stale"],"false");
        app.cad_feature(Op::Boss); app.cad.depth=50.; draw(&mut app,false); draw(&mut app,true);
        let b_entity=app.doc.entities.last().unwrap(); let eid_b=b_entity.id;
        assert_eq!(eng_qto::measure_entity_exact(b_entity).net_volume_m3,dec!(0.0008));
        assert_eq!(mm(b_entity.origin.z),800.); assert_eq!(b_entity.property_overrides["cad.source_sketch_id"],b_id.to_string());
        assert_eq!(b_entity.property_overrides["cad.source_sketch_version"],"1");
        let rev=app.doc.revision;
        app.select_committed_sketch(a_id); assert_eq!(app.doc.revision,rev); assert_eq!(app.cad.drawing.curves[0].id,a_curve);
        assert_eq!(app.cad.drawing.params.get("width_mm"),Some(dec!(100)));
        app.cad_feature(Op::Boss); app.cad.depth=200.; draw(&mut app,false); draw(&mut app,true);
        let a2=app.doc.entities.last().unwrap(); assert_eq!(mm(a2.origin.z),500.);
        assert_eq!(eng_qto::measure_entity_exact(a2).net_volume_m3,dec!(0.0012));
        assert_eq!(a2.property_overrides["cad.source_sketch_id"],a_id.to_string());
        app.cad_open(Pick); app.cad.set_sketch_parameter("width_mm","120").unwrap(); app.apply_sketch();
        assert_eq!(app.cad.drawing.version,2);
        assert_eq!(app.doc.entities.iter().find(|e|e.id==eid_a).unwrap().property_overrides["cad.source_sketch_stale"],"true");
        assert_eq!(app.doc.entities.iter().find(|e|e.id==eid_b).unwrap().property_overrides["cad.source_sketch_stale"],"false");
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();
        assert_eq!(doc.cad_sketch_archive.len(),1); assert_eq!(doc.sketches.iter().filter(|s|s.id.starts_with("profile-xy-")).count(),2);
        app.replace_document(doc); assert_eq!(app.cad.drawing.id,a_id);
        assert_eq!(app.cad.drawing.params.get("width_mm"),Some(dec!(120)));
        app.select_committed_sketch(b_id); assert_eq!(app.cad.drawing.params.get("width_mm"),Some(dec!(200)));
        assert_eq!(app.cad.drawing.z,800.); assert_eq!(app.cad.drawing.version,1);
    }
    #[test]
    fn multisketch_recovery_and_corrupt_archive_never_replace_another_sketch() {
        let mut app=EngCraftDesktopApp::initial(); app.cad_open(Rect);
        app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,60.)).unwrap(); app.apply_sketch(); let a=app.cad.drawing.id;
        app.new_working_sketch(); app.cad.start(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(200.,80.)).unwrap(); app.apply_sketch(); let b=app.cad.drawing.id;
        app.new_working_sketch(); app.cad.start(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(300.,90.)).unwrap(); let c=app.cad.drawing.id;
        let rev=app.doc.revision; let normal=app.export_snapshot(); let backup=app.recovery_snapshot();
        assert_eq!(normal.cad_sketch["id"],b.to_string()); assert_eq!(normal.cad_sketch_archive.len(),1);
        assert!(normal.recovery_cad_draft.is_null());
        let dir=std::env::temp_dir().join(Uuid::new_v4().to_string());
        recovery::backup(&dir,backup.clone()).unwrap();
        let path=std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        let old_project=app.doc.project_id.clone();app.export_dir=dir.join("protected-source");
        assert!(app.recover(&path).is_err());assert!(app.sketch_has_draft());app.discard_sketch();
        assert!(app.recover(&path).unwrap());
        assert_ne!(app.doc.project_id,old_project);
        assert_eq!(app.doc.revision,rev);
        assert_eq!(app.cad.saved.id,b); assert_eq!(app.cad.archive[0].id,a); assert_eq!(app.cad.drawing.id,c);
        app.apply_sketch(); assert_eq!(app.doc.revision,rev+1); assert_eq!(app.cad.archive.len(),2);
        std::fs::remove_dir_all(dir).unwrap();
        let doc=app.export_snapshot(); let mut bad=doc.clone(); bad.cad_sketch_archive.push(bad.cad_sketch.clone());
        let mut guard=Cad::default(); guard.restore(&bad); assert!(guard.storage_error.is_some());
        assert!(Cad::from_recovery(&bad,backup.recovery_cad_draft.clone()).is_err());
        assert!(Cad::from_recovery(&doc,doc.cad_sketch_archive[0].clone()).is_err());
        app.replace_document(bad.clone()); app.cad_open(Rect); app.apply_sketch();
        assert_eq!(app.doc.cad_sketch_archive,bad.cad_sketch_archive);
        assert_eq!(app.doc.cad_sketch,bad.cad_sketch);
        let mut legacy=normal.clone(); legacy.cad_sketch_archive.clear(); legacy.cad_sketch.as_object_mut().unwrap().remove("id");
        let mut migrated=Cad::default(); migrated.restore(&legacy); assert!(migrated.needs_id_migration); assert!(migrated.archive.is_empty());
    }
    #[test]
    fn rotated_ellipse_archive_round_trip_preserves_exact_applied_source() {
        let mut app=EngCraftDesktopApp::initial(); app.cad_open(Ellipse);
        app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(60.,80.)).unwrap(); app.cad.place(p(-40.,30.)).unwrap();
        app.apply_sketch(); let ellipse_id=app.cad.drawing.id; let original=app.doc.cad_sketch.clone();
        let expected=PI*100.*50.; assert!((app.cad.profile().unwrap().unsigned_area()-expected).abs()/expected<0.0002);
        app.new_working_sketch(); app.cad.start(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,50.)).unwrap(); app.apply_sketch();
        let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();
        assert_eq!(doc.cad_sketch_archive[0],original);
        app.replace_document(doc); assert!(app.cad.storage_error.is_none());
        app.select_committed_sketch(ellipse_id); assert_eq!(app.doc.cad_sketch,original);
        assert!((app.cad.profile().unwrap().unsigned_area()-expected).abs()/expected<0.0002);
    }
    #[test]
    fn sketch_library_buttons_create_and_select_applied_sketches() {
        let mut app=EngCraftDesktopApp::initial(); app.cad_open(Rect);
        app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(100.,60.)).unwrap(); app.apply_sketch(); let a=app.cad.drawing.id;
        let ctx=egui::Context::default(); install_solidworks_theme(&ctx);
        let render=|app:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,900.))),events,..Default::default()}, |ctx|{egui::CentralPanel::default().show(ctx,|ui|app.sketch_library_ui(ui));});
        let click=|app:&mut EngCraftDesktopApp, needle:&str| {
            let _=render(app,vec![]); let o=render(app,vec![]);
            let pos=o.shapes.iter().find_map(|s|match &s.shape {egui::Shape::Text(t) if t.galley.text().contains(needle) && s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,needle)).unwrap();
            let _=render(app,vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true,false] { let _=render(app,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]); }
        };
        click(&mut app,"新草图"); assert_ne!(app.cad.drawing.id,a);
        app.cad.start(Rect); app.cad.place(p(0.,0.)).unwrap(); app.cad.place(p(200.,60.)).unwrap(); app.apply_sketch();
        click(&mut app,&a.to_string()[..8]); assert_eq!(app.cad.drawing.id,a); assert_eq!(app.cad.drawing.curves[0].measure(),100.);
    }
    #[test]
    fn named_parameters_drive_geometry_and_retained_model_snapshot() {
        let mut app = EngCraftDesktopApp::initial();
        app.cad_open(Rect);
        app.cad.place(p(0., 0.)).unwrap();
        app.cad.place(p(100., 60.)).unwrap();
        app.cad.set_sketch_parameter("span_mm", "100").unwrap();
        app.cad.set_sketch_parameter("width_mm", "span_mm * 2 + 20").unwrap();
        app.cad.bind_selected_dimension("width_mm").unwrap();
        assert_eq!(app.cad.drawing.curves[0].measure(), 220.);
        let original = app.cad.drawing.clone();
        assert!(app.cad.set_sketch_parameter("span_mm", "width_mm / 2").is_err());
        assert!(app.cad.set_sketch_parameter("span_mm", "-20").is_err());
        assert!(app.cad.bind_selected_dimension("unknown_mm").is_err());
        assert!(app.cad.delete_sketch_parameter("span_mm").is_err());
        assert!(app.cad.drawing == original);
        app.cad.set_sketch_parameter("span_mm", "150").unwrap();
        assert_eq!(app.cad.drawing.curves[0].measure(), 320.);
        let mut elevated = app.cad.drawing.clone();
        elevated.z = 500.;
        elevated.name = "Level 500".into();
        app.cad.change(elevated).unwrap();
        app.apply_sketch();
        let rev = app.doc.revision;
        app.cad_feature(Op::Boss);
        app.cad.depth = 100.;
        let entity = app.cad.operation(None).unwrap();
        assert_eq!(mm(entity.origin.z), 500.);
        assert_eq!(eng_qto::measure_entity_exact(&entity).net_volume_m3, dec!(0.00192));
        let id = entity.id;
        app.doc.entities.push(entity);
        app.cad.op = Op::None;
        app.cad_open(Pick);
        app.cad.set_sketch_parameter("span_mm", "200").unwrap();
        app.apply_sketch();
        assert_eq!(app.doc.revision, rev + 1);
        let prior = app.doc.entities.iter().find(|e| e.id == id).unwrap();
        assert_eq!(prior.property_overrides.get("cad.source_sketch_stale").map(String::as_str), Some("true"));
        assert_eq!(eng_qto::measure_entity_exact(prior).net_volume_m3, dec!(0.00192));
        assert_eq!(app.cad.drawing.curves[0].measure(), 420.);
        let (_, reloaded) = unpack_ecp_bundle(&pack_ecp_bundle(&app.export_snapshot()).unwrap()).unwrap();
        app.replace_document(reloaded);
        assert_eq!(app.cad.drawing.z, 500.);
        assert_eq!(app.cad.drawing.name, "Level 500");
        assert_eq!(app.cad.drawing.params.get("width_mm"), Some(dec!(420)));
        assert_eq!(app.cad.drawing.curves[0].dimension_expr.as_deref(), Some("width_mm"));
        assert_eq!(app.cad.drawing.curves[0].measure(), 420.);
    }
    #[test]
    fn sketch_parameter_ui_buttons_apply_and_unbind() {
        let ctx = egui::Context::default();
        install_solidworks_theme(&ctx);
        let mut cad = Cad::default();
        cad.start(Rect);
        cad.place(p(0., 0.)).unwrap(); cad.place(p(100., 60.)).unwrap();
        let render = |cad: &mut Cad, events: Vec<egui::Event>| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1800., 1800.))),
            events, ..Default::default()
        }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| cad.properties(ui)); });
        let click = |cad: &mut Cad, label: &str| {
            let _ = render(cad, vec![]);
            let output = render(cad, vec![]);
            let pos = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label && s.clip_rect.contains(t.pos) => Some(t.pos + t.galley.size()*0.5),
                _ => None,
            }).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing UI button {label}"));
            let _ = render(cad, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let _ = render(cad, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
        };
        click(&mut cad, "草图参数与方程式（mm）");
        cad.parameter_name = "span_mm".into(); cad.parameter_expression = "180".into();
        click(&mut cad, "保存草图参数");
        assert_eq!(cad.drawing.params.get("span_mm"), Some(dec!(180)));
        let _ = render(&mut cad, vec![]);
        cad.binding_expression = "span_mm + 20".into();
        click(&mut cad, "应用尺寸表达式");
        assert_eq!(cad.drawing.curves[0].measure(), 200.);
        click(&mut cad, "解除尺寸表达式");
        assert!(cad.drawing.curves[0].dimension_expr.is_none());
        assert_eq!(cad.drawing.curves[0].measure(), 200.);
        click(&mut cad, "检查闭合轮廓与面积");
        assert!(cad.message.contains("12000.000"), "{}", cad.message);
        let mut framed=cad.drawing.clone();framed.frame=XYFrame{origin_x_mm:500.,origin_y_mm:200.,rotation_deg:45.};cad.change(framed).unwrap();
        click(&mut cad,"工作平面坐标与旋转");click(&mut cad,"重置工作平面XY坐标");
        assert!(cad.drawing.frame.is_identity());assert_eq!(cad.drawing.curves[0].measure(),200.);
        cad.history(false);assert_eq!(cad.drawing.frame.rotation_deg,45.);
    }

    #[test]
    fn formal_save_excludes_working_draft_but_recovery_retains_it_at_same_revision() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let mut app = EngCraftDesktopApp::initial();
        app.export_dir = dir.clone();
        app.project_file = "normal.ecp".into();
        app.cad_open(Rect);
        app.cad.place(p(0., 0.)).unwrap();
        app.cad.place(p(100., 60.)).unwrap();
        app.apply_sketch();
        let rev = app.doc.revision;
        let saved = app.recovery_snapshot();
        let mut draft = app.cad.drawing.clone(); draft.curves[0].resize(120.);
        app.cad.change(draft).unwrap();
        assert!(app.sketch_has_draft());
        app.export_format("ecp");
        let normal = std::fs::read(dir.join("normal.ecp")).unwrap();
        let (_, normal) = unpack_ecp_bundle(&normal).unwrap();
        let mut check = Cad::default(); check.restore(&normal);
        assert_eq!(check.drawing.curves[0].measure(), 100.);
        assert!(normal.recovery_cad_draft.is_null());
        assert_eq!(normal.revision, rev);
        let recovered = app.recovery_snapshot();
        assert_ne!(serde_json::to_vec(&saved).unwrap(), serde_json::to_vec(&recovered).unwrap());
        assert!(!recovered.recovery_cad_draft.is_null());
        recovery::backup(&dir.join(".engos-recovery"), recovered).unwrap();
        let path = std::fs::read_dir(dir.join(".engos-recovery")).unwrap().next().unwrap().unwrap().path();
        assert!(app.recover(&path).is_err());assert!(app.sketch_has_draft());app.discard_sketch();
        assert!(app.recover(&path).unwrap());
        assert_eq!(app.doc.revision, rev);
        assert!(app.sketch_has_draft());
        assert_eq!(app.cad.drawing.curves[0].measure(), 120.);
        assert_eq!(app.cad.saved.curves[0].measure(), 100.);
        app.apply_sketch();
        assert_eq!(app.doc.revision, rev + 1);
        app.export_format("ecp");
        let (_, saved) = unpack_ecp_bundle(&std::fs::read(dir.join(&app.project_file)).unwrap()).unwrap();
        check.restore(&saved);
        assert_eq!(check.drawing.curves[0].measure(), 120.);
        assert!(saved.recovery_cad_draft.is_null());
        assert_eq!(saved.revision, rev + 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn extend_and_split_validate_and_preserve_undo() {
        let mut cad = Cad::default();
        cad.drawing.curves.push(Curve::new(Line, vec![p(0., 0.), p(100., 0.)]));
        cad.selected = Some(0);
        cad.size = 50.;
        cad.modify("延伸实体").unwrap();
        assert_eq!(cad.drawing.curves[0].measure(), 150.);
        cad.history(false);
        assert_eq!(cad.drawing.curves[0].measure(), 100.);
        cad.history(true);
        assert_eq!(cad.drawing.curves[0].measure(), 150.);
        cad.selected = Some(0);
        cad.size = 40.;
        cad.modify("分割实体").unwrap();
        assert_eq!(cad.drawing.curves.len(), 2);
        assert_eq!(cad.drawing.curves[0].measure(), 40.);
        assert_eq!(cad.drawing.curves[1].measure(), 110.);
        assert_eq!(cad.drawing.curves[0].pts[1], cad.drawing.curves[1].pts[0]);
        let before = cad.drawing.clone();
        cad.selected = Some(0);
        assert!(cad.modify("分割实体").is_err());
        assert!(cad.modify("延伸实体").is_err());
        assert!(before == cad.drawing);
        cad.history(false);
        assert_eq!(cad.drawing.curves.len(), 1);
        assert_eq!(cad.drawing.curves[0].measure(), 150.);
    }

    #[test]
    fn offsets_keep_analytic_geometry_and_reject_collapsed_circle() {
        for (kind, pts) in [
            (Line, vec![p(0., 0.), p(10., 0.)]),
            (Circle, vec![p(0., 0.), p(10., 0.)]),
            (Arc, vec![p(10., 0.), p(0., 10.), p(-10., 0.)]),
        ] {
            let mut c = Cad::default();
            c.drawing.curves.push(Curve::new(kind, pts));
            c.selected = Some(0);
            c.size = 2.;
            c.modify("等距实体").unwrap();
            let copy = &c.drawing.curves[1];
            assert_eq!(copy.kind, kind);
            assert!(
                (len(copy.pts[0] - c.drawing.curves[0].pts[0])
                    - if kind == Circle { 0. } else { 2. })
                .abs()
                    < 1e-6
            );
            if kind == Circle {
                assert_eq!(copy.measure(), 24.);
                c.reverse = true;
                c.size = 11.;
                assert!(c.modify("等距实体").is_err());
                assert_eq!(c.drawing.curves.len(), 2);
            }
        }
    }
}

impl EngCraftDesktopApp{
    pub(super) fn discard_feature(&mut self){
        self.cad.part_draft=None;
        self.cad.op=Op::None;
        self.cad.model.rebuild=None;
        self.cad.model.copies.clear();
        self.cad.model.difference_preview_inputs=None;
        self.cad.model.feature_preview_input=None;
        self.cad.preview=None;
        self.cad.preview_error=None;
        self.cad.preview_key=None;
        self.cad.pending_edit=None;
        self.cad.points.clear();
        self.active_command=ActiveCommand::None;
        self.notify("已清除未确认预览",false);
    }
    pub(super) fn context_history(&mut self,redo:bool){
        if self.proposal_has_pending()||self.drawing.has_pending_edit(){self.notify("请先确认或取消候选，再撤销或重做",true);return;}
        if self.instance_mode(){self.instance_history(redo);return;}
        if self.cad.editing{
            if (if redo{&self.cad.redo}else{&self.cad.undo}).is_empty(){self.notify("没有可用的草图记录",true);}
            else{self.cad.history(redo);}
        }else if self.active_module==ModuleId::Drawing2D{self.drawing.history(redo,&mut self.doc);}
        else if self.batch_available(redo){if redo{self.redo_proposal()}else{self.undo_proposal()}}
        else{self.model_history(redo);}
    }
    pub(super) fn cad_edit_menu(&mut self,ui:&mut Ui){
        if self.instance_mode(){
            for (redo,name) in [(false,"撤销实例操作"),(true,"重做实例操作")]{if ui.button(crate::localize::tr(ui.ctx(),name)).clicked(){self.instance_history(redo);ui.close_menu();}}
            return;
        }
        for (redo,name) in [(false,"撤销草图"),(true,"重做草图")]{
            let available=self.cad.editing && !(if redo{&self.cad.redo}else{&self.cad.undo}).is_empty();
            if ui.add_enabled(available,egui::Button::new(crate::localize::tr(ui.ctx(),name))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"需要对应的草图操作记录")).clicked(){self.cad.history(redo);ui.close_menu();}
        }
        for (redo,name) in [(false,"撤销特征"),(true,"重做特征")]{
            if ui.add_enabled(!self.cad_active(),egui::Button::new(crate::localize::tr(ui.ctx(),name))).on_disabled_hover_text(crate::localize::tr(ui.ctx(),"请先结束草图或特征预览")).clicked(){self.model_history(redo);ui.close_menu();}
        }
        if ui.add_enabled(self.cad.editing,egui::Button::new(crate::localize::tr(ui.ctx(),"取消草图并恢复初始状态"))).clicked(){
            self.discard_sketch();
            ui.close_menu();
        }
    }
    pub(super) fn feature_menu(&mut self,ui:&mut Ui){
        for op in [Op::Boss,Op::Cut,Op::Hole,Op::Fillet,Op::Chamfer,Op::Shell,Op::Draft,Op::Revolve,Op::Sweep,Op::Loft,Op::Rib,Op::Pattern,Op::CircularPattern,Op::RectangularPattern,Op::Mirror,Op::Split,Op::Merge,Op::Subtract,Op::Intersect]{
            if ui.button(crate::localize::tr(ui.ctx(),op.title())).clicked(){self.cad_feature(op);ui.close_menu();}
        }
    }
    pub(super) fn cad_insert_menu(&mut self,ui:&mut Ui){
        ui.menu_button(crate::localize::tr(ui.ctx(),"草图元素"),|ui|{
            for tool in [Line,Rect,Center,Circle,Circle3,Ellipse,Arc,Slot,ArcSlot,Poly,Spline,Text,RefPoint]{
                if ui.button(crate::localize::tr(ui.ctx(),tool.title())).on_hover_text(crate::localize::tr(ui.ctx(),tool.hint())).clicked(){self.cad_open(tool);ui.close_menu();}
            }
        });
        ui.menu_button(crate::localize::tr(ui.ctx(),"建模特征"),|ui|self.feature_menu(ui));
    }
    pub(super) fn sketch_helpers(&mut self,ui:&mut Ui){
        if ui.button(crate::localize::tr(ui.ctx(),"轮廓诊断")).clicked(){self.profile_report();ui.close_menu();}
        ui.checkbox(&mut self.osnap_enabled,crate::localize::tr(ui.ctx(),"对象捕捉"));
        ui.checkbox(&mut self.snap_grid,crate::localize::tr(ui.ctx(),"栅格捕捉"));
        for (label,t) in [("智能尺寸",Dim),("几何关系",Pick),("剪裁实体",Trim)]{
            if ui.button(crate::localize::tr(ui.ctx(),label)).clicked(){self.cad_open(t);ui.close_menu();}
        }
        for name in ["等距实体","镜像实体","草图阵列","草图圆角","草图倒角","延伸实体","分割实体","移动草图对象","复制草图对象","旋转草图对象","草图圆周阵列","两线圆角","两线倒角","延伸至直线边界","修剪至直线边界","集合移动","集合复制","任意直线镜像","矩形草图阵列"]{
            if ui.button(crate::localize::tr(ui.ctx(),name)).clicked(){if self.cad.sketch_transform_preview.is_some(){self.cad.message="请先确认或取消草图变换候选".into();}else{self.cad_open(Pick);self.cad.pending_edit=Some(name);self.cad.axis_y=false;self.cad.reverse=false;if is_sketch_pair_edit(name){self.cad.sketch_transform.other=None;self.cad.sketch_transform.start_endpoint=false;}if is_sketch_group_edit(name){self.cad.sketch_transform.members.clear();}}ui.close_menu();}
        }
    }
}

fn track_line(start: P, end: P, (ortho,polar): (bool,bool)) -> P {
    let v = end - start;
    if ortho {
        if v.x.abs() >= v.y.abs() {p(end.x,start.y)} else {p(start.x,end.y)}
    } else if polar {
        let step = PI / 12.;
        let angle = (v.y.atan2(v.x) / step).round() * step;
        start + p(angle.cos(),angle.sin()) * len(v)
    } else {
        end
    }
}

#[test]
fn line_tracking_respects_origin_and_priority() {
    let a=p(7.,3.);
    let b=p(12.,7.);
    assert_eq!(track_line(a,b,(true,true)),p(12.,3.));
    assert_eq!(track_line(a,b,(false,false)),b);
    let v=track_line(a,b,(false,true))-a;
    assert!((v.x-v.y).abs()<1e-8 && (len(v)-len(b-a)).abs()<1e-8);
}

impl EngCraftDesktopApp {
    pub(super) fn profile_problem(&self) -> Option<String> {
        if self
            .cad
            .drawing
            .curves
            .iter()
            .all(|c| c.construction || matches!(c.kind, Text | RefPoint))
        {
            return None;
        }
        self.cad
            .profile()
            .err()
            .map(|e| format!("闭合区域建模检查 · {e}（开放路径可用于扫掠）"))
    }
    fn profile_report(&mut self) {
        let mut lines = Vec::new();
        let mut ends = Vec::new();
        for (i, c) in self.cad.drawing.curves.iter().enumerate() {
            if c.construction || matches!(c.kind, Text | RefPoint) {
                continue;
            }
            match c.sample() {
                Err(e) => lines.push(format!("图元 {} · {e}", i + 1)),
                Ok(path) => {
                    if let (Some(&a), Some(&b)) = (path.first(), path.last()) {
                        if !near(a, b) {
                            ends.extend([(i + 1, a), (i + 1, b)])
                        }
                    }
                }
            }
        }
        for &(i, q) in &ends {
            let degree = ends.iter().filter(|(_, r)| near(q, *r)).count();
            if degree == 2 {
                continue;
            }
            let problem = if degree > 2 {
                format!("分支端点（{degree} 条边）")
            } else {
                ends.iter()
                    .filter(|(j, _)| *j != i)
                    .map(|(j, r)| (*j, len(q - *r)))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(j, d)| format!("未连接 · 最近图元 {j} 端点相距 {d:.4} mm"))
                    .unwrap_or_else(|| "未连接".into())
            };
            lines.push(format!(
                "图元 {i} · ({:.4}, {:.4}) mm · {problem}",
                q.x, q.y
            ));
        }
        match self.cad.profile() {
            Ok(area) => {
                lines.insert(
                    0,
                    format!(
                        "{} 个闭合区域 · 总净面积 {:.3} mm²",
                        area.0.len(),
                        area.unsigned_area()
                    ),
                );
                for (i, poly) in area.0.iter().enumerate() {
                    lines.push(format!(
                        "区域 {} · {} 个内孔 · {:.3} mm²",
                        i + 1,
                        poly.interiors().len(),
                        poly.unsigned_area()
                    ));
                }
            }
            Err(e) => lines.insert(0, e.into()),
        }
        lines.push(
            "按当前草图采样，端点容差 0.001 mm。构造线、文本及参照点不参与，开放路径可用于扫掠。".into(),
        );
        self.show_report("草图轮廓诊断", lines.join("\n"));
    }
}

#[test]
fn diagnostics_use_live_geometry_without_committing() {
    let mut a = EngCraftDesktopApp::initial();
    let rev = a.doc.revision;
    a.cad.drawing.curves = vec![
        Curve::new(Line, vec![p(0., 0.), p(10., 0.)]),
        Curve::new(Line, vec![p(10.2, 0.), p(10., 5.)]),
    ];
    a.profile_report();
    assert!(a.manager.report.take().unwrap().1.contains("0.2000 mm"));
    assert!(a.profile_problem().is_some());
    a.cad.drawing.curves = vec![
        Curve::new(Rect, vec![p(0., 0.), p(10., 10.)]),
        Curve::new(Rect, vec![p(1., 1.), p(3., 3.)]),
    ];
    a.profile_report();
    assert!(a
        .manager
        .report
        .take()
        .unwrap()
        .1
        .contains("1 个内孔 · 96.000"));
    assert!(a.profile_problem().is_none());
    assert_eq!(a.doc.revision, rev);
}

pub(super) fn check_body(e: &EngineeringEntity) -> Res<()> {
    if !e.property_overrides.contains_key(KEY) {
        return Ok(());
    }
    let body = Body::load(e)?;
    if body.0.iter().any(|l| !l.area.is_valid()) {
        return Err("实体截面自交或内孔无效");
    }
    if (mm(e.dims.height) - body.height()).abs() > 0.000001 {
        return Err("实体高度与轮廓层不一致");
    }
    Ok(())
}

#[test]
fn invalid_layer_data_prevents_fallback_export() {
    let mut a = EngCraftDesktopApp::initial();
    let e = &mut a.doc.entities[0];
    e.property_overrides.insert(KEY.into(), "[]".into());
    assert!(Body::load(e).is_err());
    assert!(a.sheet_issues().iter().any(|s| s.contains("轮廓层")));
    let mut body = Body::solid(box_region(120., 40.), 30.);
    let mut target = a.doc.entities[0].clone();
    body.store(&mut target).unwrap();
    assert!(check_body(&target).is_ok());
    let saved = target.clone();
    body.0.push(body.0[0].clone());
    assert!(body.store(&mut target).is_err());
    assert_eq!(saved, target);
}

#[test]
fn fusion_blank_to_model_to_schedule_assembly_simulation_vo_and_review_roundtrip(){
    let mut a=EngCraftDesktopApp::blank();
    assert!(a.doc.entities.is_empty()&&a.doc.model_features.is_empty()&&a.doc.cad_sketch_archive.is_empty());
    assert!(a.doc.mates.is_empty()&&a.doc.simulation_cases.is_empty()&&a.doc.vo_baseline.is_none());
    let ctx=egui::Context::default();
    let frame=|a:&mut EngCraftDesktopApp,key:Option<egui::Key>|{
        let mut input=egui::RawInput::default();
        if let Some(key)=key{for pressed in [true,false]{input.events.push(egui::Event::Key{key,physical_key:None,pressed,repeat:false,modifiers:Default::default()});}}
        let _=ctx.run(input,|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.cad_panel(ui));});
    };
    a.cad_open(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(4000.,200.)).unwrap();
    let blank_id=a.doc.project_id.clone();a.start_project();assert_eq!(a.doc.project_id,blank_id);
    a.lock_vo_baseline();assert!(a.doc.vo_baseline.is_none());
    assert!(a.export_snapshot().cad_sketch.is_null() && !a.recovery_snapshot().recovery_cad_draft.is_null());
    a.apply_sketch();
    a.cad_feature(Op::Boss);a.cad.depth=200.;a.cad.model.material=Some("mat-steel-s355".into());a.cad.model.category=Some(EntityCategory::BimBeam);
    frame(&mut a,None);frame(&mut a,Some(egui::Key::Enter));
    assert_eq!(a.doc.entities.len(),1);let source=a.doc.entities[0].id;
    assert_eq!(eng_qto::measure_entity_exact(&a.doc.entities[0]).net_volume_m3,dec!(0.16));
    a.cad_feature(Op::Pattern);a.cad.model.axis=1;a.cad.spacing=500.;a.cad.count=2;
    frame(&mut a,None);frame(&mut a,Some(egui::Key::Enter));
    assert_eq!(a.doc.entities.len(),2);let next=a.doc.entities[1].id;
    let first=a.doc.entities[0].clone();let second=a.doc.entities[1].clone();
    assembly::AssemblyState::add_mate(&mut a.doc.mates,&first,&second,eng_bim::MateKind::Distance,"100").unwrap();
    a.doc.entities[0].time.start_day=1;a.doc.entities[0].time.end_day=5;
    a.doc.entities[1].time.start_day=1;a.doc.entities[1].time.end_day=5;a.doc.entities[1].time.predecessors=vec![source];a.doc.entities[1].time.lag_days=2;
    a.schedule_action(true);
    assert_eq!((a.doc.entities[1].time.start_day,a.doc.entities[1].time.end_day),(7,11));
    a.selected_id=Some(source);a.sim_state.gravity_enabled=false;a.sim_state.load_input="10".into();
    a.sim_run_with_state(SimulationDomain::PhysicalStructural);
    assert!(a.sim_result.is_some());assert_eq!(a.doc.simulation_cases.len(),1);
    a.lock_vo_baseline();a.confirm_test_vo_baseline();assert_eq!(a.doc.vo_baseline.as_ref().unwrap().entities.len(),2);
    a.doc.workflow.steps=[eng_bundle::StepStatus::Done;12];
    a.cad_open(Pick);let mut changed=a.cad.drawing.clone();changed.curves[0].resize(4500.);a.cad.change(changed).unwrap();a.apply_sketch();
    assert_eq!(a.doc.entities[0].id,source);assert_eq!(a.doc.entities[1].id,next);
    assert_eq!(eng_qto::measure_entity_exact(&a.doc.entities[0]).net_volume_m3,dec!(0.16));
    assert!(a.doc.model_features.iter().all(|f|f.review_reason.is_some()));
    assert!(a.doc.workflow.needs_review[1]&&a.doc.workflow.needs_review[7]);
    assert!(a.sim_result.is_none());
    a.run_review();assert!(a.manager.review.as_ref().unwrap().csv().contains("来源草图"));
    a.switch_module(ModuleId::Features);a.mark_and_advance(eng_bundle::StepStatus::Done);assert_eq!(a.active_module,ModuleId::Features);
    let doc=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap().1;
    let records=doc.model_features.clone();let cases=doc.simulation_cases.clone();
    a.replace_document(doc);
    assert_eq!(a.doc.model_features,records);assert_eq!(a.doc.simulation_cases,cases);
    assert_eq!(a.doc.mates.len(),1);assert_eq!(a.doc.entities[1].time.predecessors,vec![source]);
    assert_eq!(a.doc.vo_baseline.as_ref().unwrap().entities.len(),2);assert!(a.doc.workflow.needs_review[1]);
    a.start_project();
    assert!(a.doc.entities.is_empty()&&a.doc.model_features.is_empty()&&a.doc.cad_sketch_archive.is_empty()&&a.doc.mates.is_empty()&&a.doc.simulation_cases.is_empty()&&a.doc.vo_baseline.is_none());
    assert_ne!(a.doc.project_id,blank_id);assert!(a.baseline.entities.is_empty());assert!(a.doc.sketches.is_empty());
}

#[test]
fn compact_sketch_tree_selection_and_capture(){
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);assert_eq!(a.left_tab,LeftTab::PropertyMgr);a.cad.start(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(100.,60.)).unwrap();a.cad.selected=Some(0);
 crate::compact_ui_tests::capture(&mut a,"UI01_after_01");crate::compact_ui_tests::click(&mut a,"参数");assert_eq!(a.sidebar.pages[0],3);crate::compact_ui_tests::click(&mut a,"工作平面");assert_eq!(a.sidebar.pages[0],2);crate::compact_ui_tests::click(&mut a,"图元与尺寸");assert_eq!(a.sidebar.pages[0],1);crate::compact_ui_tests::assert_no_sidebar_guide(&mut a);assert!(!a.guide_open);
}

#[test]
fn cad_i18n_actual_english_sketch_feature_and_failure(){
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(100.,60.)).unwrap();a.cad.selected=Some(0);
    a.cad.drawing.name="用户原名 A-17".into();a.cad.sketch_name_draft=a.cad.drawing.name.clone();let draft=serde_json::to_value(&a.cad.drawing).unwrap();let doc=serde_json::to_value(&a.doc).unwrap();
    crate::compact_ui_tests::capture(&mut a,"UI02A_01_zh");a.toggle_ui_language(&egui::Context::default());assert_eq!(a.ui_lang,UiLang::EnUs);assert_eq!(serde_json::to_value(&a.cad.drawing).unwrap(),draft);assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);
    crate::compact_ui_tests::capture(&mut a,"UI02A_01_en");crate::compact_ui_tests::click(&mut a,"Workplanes");assert_eq!(a.sidebar.pages[0],2);crate::compact_ui_tests::capture(&mut a,"UI02A_01_en_workplane");crate::compact_ui_tests::click(&mut a,"Geometry & dimensions");
    crate::compact_ui_tests::click(&mut a,"Apply sketch");assert!(!a.sketch_has_draft());assert_eq!(a.cad.drawing.name,"用户原名 A-17");
    // Use the real sketch-panel action, not a bypass of feature commit.
    crate::compact_ui_tests::click(&mut a,"Extrude");assert_eq!(a.active_module,ModuleId::Features);a.cad.depth=100.;crate::compact_ui_tests::capture(&mut a,"UI02A_02_en_feature_preview");assert!(a.cad_preview().is_some());assert!(a.doc.entities.is_empty());
    crate::compact_ui_tests::click(&mut a,"✓ Confirm feature  Enter");assert_eq!(a.doc.entities.len(),1);assert_eq!(eng_qto::measure_entity_exact(&a.doc.entities[0]).net_volume_m3,rust_decimal_macros::dec!(0.0006));
    let committed=serde_json::to_value(&a.doc).unwrap();a.toggle_ui_language(&egui::Context::default());assert_eq!(serde_json::to_value(&a.doc).unwrap(),committed);crate::compact_ui_tests::capture(&mut a,"UI02A_02_zh_committed");
    a.toggle_ui_language(&egui::Context::default());a.switch_module(ModuleId::Sketch);a.new_working_sketch();a.cad.start(Line);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(100.,0.)).unwrap();crate::compact_ui_tests::click(&mut a,"Profile check");crate::compact_ui_tests::click(&mut a,"Check closure and area");assert!(a.cad.message.contains("轮廓"));crate::compact_ui_tests::capture(&mut a,"UI02A_01_en_open_profile_error");
    let ctx=egui::Context::default();crate::localize::set_context(&ctx,UiLang::EnUs);assert!(crate::localize::tr_message(&ctx,&a.cad.message).contains("Profile is open"));assert_eq!(a.doc.entities.len(),1);
}

/// Bounded assembly orientation; use exact integer dimension swaps for true
/// boxes and the same verified horizontal layer transform for actual profiles.
/// The normalized local minimum is the occurrence coordinate anchor.
pub(crate) fn quarter_turn_instance_shape(source:&EngineeringEntity,turns:u8)->Result<EngineeringEntity,String>{
    if turns>3{return Err("实例朝向须为0/90/180/270°".into());}
    let mut local=source.clone();if eng_bim::KernelBrepEvidence::from_entity(source)?.is_some(){local.property_overrides.remove(eng_bim::KERNEL_BREP_KEY);}local.origin=FixedPoint3D::ORIGIN;
    if turns==0{return Ok(local);}
    if local.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){return Err("立罐当前仅验证原始Z轴层体；旋转实例需独立验证".into());}
    if local.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){return Err("箱梁仅验证X轴朝向；旋转实例需独立截面变换验证".into());}
    if eng_constraints::is_plain_solid_box(&local){
        if turns%2==1{std::mem::swap(&mut local.dims.length,&mut local.dims.width);}
        return Ok(local);
    }
    if !local.property_overrides.contains_key(KEY)||eng_constraints::spatial_pair(&local,&local).basis!=eng_constraints::SpatialBasis::LayeredPolygon{
        return Err("实例旋转仅支持已验证实心体或水平层体；包络、圆管或网格不支持".into());
    }
    model::rotated_instance_profile(local,turns).map_err(str::to_string)
}

#[test]
fn r13_opening_display_material_layers_match_physical_quantity(){
    let mut e=EngCraftDesktopApp::initial().doc.entities[0].clone();
    e.category=EntityCategory::BimWall;e.dims=ExactDimension3D::from_mm(4000,300,3000);e.property_overrides.clear();e.cylinder=None;
    e.openings=vec![eng_core::ExactOpening{id:"w".into(),label:"w".into(),orientation:Some(eng_core::OpeningOrientation::WallXzThroughY),width:FixedLength::from_mm(1000),height:FixedLength::from_mm(2000),offset_x:FixedLength::from_mm(500),sill_height:FixedLength::from_mm(500)}];
    let body=native_opening_body(&e).unwrap();assert_eq!(body.0.len(),3);
    assert!((body.volume()/1e9-3.).abs()<1e-10);
    assert!((body.0[1].area.unsigned_area()-900000.).abs()<1e-8);
    assert_eq!(body.0[1].area.0.len(),2);
    e.category=EntityCategory::BimSlab;e.dims=ExactDimension3D::from_mm(4000,3000,250);e.openings[0].orientation=Some(eng_core::OpeningOrientation::SlabXyThroughZ);e.openings[0].height=FixedLength::from_mm(500);
    let body=native_opening_body(&e).unwrap();assert_eq!(body.0.len(),1);assert_eq!(body.0[0].area.0[0].interiors().len(),1);assert!((body.volume()/1e9-2.875).abs()<1e-10);
    let triangles=body.0[0].area.0[0].earcut_triangles_iter().collect::<Vec<_>>();let net=triangles.iter().map(|t|t.unsigned_area()).sum::<f64>();assert!((net-11_500_000.).abs()<1e-6);
    e.openings[0].orientation=None;assert!(native_opening_body(&e).is_err());
}

#[test]
fn r17b_actual_missing_tangent_and_collinear_choices(){
    use crate::compact_ui_tests::{full_click,full_has_label,capture,click};
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Line);
    let original_doc=serde_json::to_value(&a.doc).unwrap();
    a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(4000.,0.)).unwrap();
    let mut d=a.cad.drawing.clone();d.curves[0].construction=true;a.cad.change(d).unwrap();
    let datum=a.cad.drawing.curves[0].id;
    a.cad.start(Circle);a.cad.place(p(2000.,900.)).unwrap();a.cad.place(p(2500.,900.)).unwrap();a.cad.selected=Some(1);a.sidebar.pages[0]=1;
    let id=a.cad.drawing.curves[1].id;let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"几何关系 · 自由");
    assert!(full_has_label(&mut a,&ctx,"圆-直线相切（左侧）"),"actual Circle geometry relation list lacks tangency to earlier line");
    full_click(&mut a,&ctx,"圆-直线相切（左侧）");
    assert_eq!(a.cad.drawing.curves[1].rule,Rule::TangentLeft);
    assert_eq!(a.cad.drawing.curves[1].reference_id,Some(datum));
    assert_eq!(a.cad.drawing.curves[1].pts[0],p(2000.,500.));assert_eq!(a.cad.drawing.curves[1].pts[1],p(2000.,0.));
    assert_eq!(local_freedom(&a.cad.drawing.curves[1]),Some(2));
    capture(&mut a,"R17B_zh_tangent_left");
    a.ui_lang=UiLang::EnUs;capture(&mut a,"R17B_en_tangent_left");
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Circle-line tangent (left)");full_click(&mut a,&ctx,"Circle-line tangent (right)");
    assert_eq!(a.cad.drawing.curves[1].pts[0],p(2000.,-500.));assert_eq!(a.cad.drawing.curves[1].reference_id,Some(datum));
    capture(&mut a,"R17B_en_tangent_right");
    a.ui_lang=UiLang::ZhCn;let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"圆-直线相切（右侧）");full_click(&mut a,&ctx,"圆-直线相切（左侧）");
    // The dimensional expression remains independent of the positional relation.
    a.cad.bind_selected_dimension("1000").unwrap();
    a.cad.start(Line);a.cad.place(p(500.,800.)).unwrap();a.cad.place(p(1500.,800.)).unwrap();a.cad.selected=Some(2);
    let mut d=a.cad.drawing.clone();d.curves[2].construction=true;a.cad.change(d).unwrap();a.cad.start(Pick);a.cad.selected=Some(2);
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"几何关系 · 自由");crate::compact_ui_tests::capture_context(&mut a,&ctx,"R17B_zh_collinear_choices");assert!(full_has_label(&mut a,&ctx,"共线"));full_click(&mut a,&ctx,"共线");
    let line=&a.cad.drawing.curves[2];assert_eq!(line.reference_id,Some(datum));assert_eq!(line.pts,vec![p(500.,0.),p(1500.,0.)]);assert_eq!(local_freedom(line),Some(2));
    capture(&mut a,"R17B_zh_collinear");
    // Finite segment may end before the contact: analytic datum is infinite.
    let mut d=a.cad.drawing.clone();d.curves[0].pts=vec![p(0.,100.),p(1000.,100.)];a.cad.change(d).unwrap();
    assert_eq!(a.cad.drawing.curves[1].pts[0],p(2000.,600.));assert_eq!(a.cad.drawing.curves[1].pts[1],p(2000.,100.));assert_eq!(a.cad.drawing.curves[2].pts,vec![p(500.,100.),p(1500.,100.)]);
    a.cad.selected=Some(1);capture(&mut a,"R17B_zh_reference_follow");
    let before=a.cad.drawing.clone();a.cad.remove(0);assert!(a.cad.message.contains("仍被"));assert!(a.cad.drawing==before);
    let mut bad=before.clone();bad.curves[1].reference_id=Some(id);assert!(a.cad.change(bad).is_err());assert!(a.cad.drawing==before);
    let mut bad=before.clone();bad.curves[0].pts[1]=bad.curves[0].pts[0];assert!(a.cad.change(bad).is_err());assert!(a.cad.drawing==before);
    let mut fix=before.clone();fix.curves[0].rule=Rule::Fixed;a.cad.change(fix).unwrap();let fixed=a.cad.drawing.clone();let mut bad=fixed.clone();bad.curves[0].pts[0].y+=20.;assert!(a.cad.change(bad).is_err());assert!(a.cad.drawing==fixed);
    a.cad.history(false);assert!(a.cad.drawing==before);a.cad.history(true);assert!(a.cad.drawing==fixed);
    assert!(a.doc.entities.is_empty());
    let area=128.*0.5*500_f64.powi(2)*(TAU/128.).sin();let measured_area=a.cad.profile().unwrap().unsigned_area();println!("R17B actual polygon area={measured_area:.12} vs independently calculated {area:.12}");assert!((measured_area-area).abs()<0.001,"polygon area error beyond 0.001 mm2");
    // Draft was not applied or silently written by changing a geometric relation.
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),original_doc);click(&mut a,"应用草图");assert!(!a.sketch_has_draft());assert_eq!(a.cad.drawing.version,1);
    click(&mut a,"拉伸");assert_eq!(a.active_module,ModuleId::Features);a.cad.depth=1000.;capture(&mut a,"R17B_zh_extrude_preview");assert!(a.cad_preview().is_some());assert!(a.doc.entities.is_empty());
    click(&mut a,"✓ 确认特征  Enter");assert_eq!(a.doc.entities.len(),1);
    let entity=a.doc.entities[0].clone();assert_eq!(entity.property_overrides["cad.source_sketch_id"],a.cad.drawing.id.to_string());assert_eq!(entity.property_overrides["cad.source_sketch_version"],"1");
    assert_eq!(serde_json::from_str::<Vec<Uuid>>(&entity.property_overrides["cad.source_sketch_curve_ids"]).unwrap(),vec![id]);
    let actual:f64=eng_qto::measure_entity_exact(&entity).net_volume_m3.to_string().parse().unwrap();let expected=area*1000./1e9;
    assert!((actual-expected).abs()<1e-8,"actual {actual}, expected numerical polygon {expected}");assert!(actual<PI*0.25);
    let report=eng_qto::run_qto(&a.doc.entities,&eng_props::PropertyLibrary::default());assert!(report.lines.is_empty());assert_eq!(report.unclassified_draft_ids,vec![entity.id]);
    println!("R17B 128-sided area={area:.9} mm2; 1000mm extrusion QTO={actual:.12} m3 expected={expected:.12} analytic cylinder={:.12}",PI*0.25);
    capture(&mut a,"R17B_zh_committed");
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut restored=Cad::default();restored.restore(&doc);
    assert!(restored.storage_error.is_none());assert_eq!(restored.drawing.curves[1].id,id);assert_eq!(restored.drawing.curves[1].reference_id,Some(datum));assert_eq!(restored.drawing.curves[1].rule,Rule::TangentLeft);assert_eq!(restored.drawing.curves[1].pts[0],p(2000.,600.));assert_eq!(restored.drawing.curves[2].rule,Rule::Collinear);assert_eq!(eng_qto::measure_entity_exact(&doc.entities[0]).net_volume_m3,eng_qto::measure_entity_exact(&entity).net_volume_m3);
    a.edit_entity_source_sketch(entity.id);let mut d=a.cad.drawing.clone();d.curves[1].dimension_expr=Some("1200".into());a.cad.change(d).unwrap();assert_eq!(a.cad.drawing.curves[1].pts[0],p(2000.,700.));click(&mut a,"应用草图");assert_eq!(a.doc.entities[0].property_overrides["cad.source_sketch_stale"],"true");assert_eq!(eng_qto::measure_entity_exact(&a.doc.entities[0]).net_volume_m3,eng_qto::measure_entity_exact(&entity).net_volume_m3);
}

#[test]
fn r17b_rotated_datum_reference_directions_and_invalid_profile(){
    let mut c=Cad::default();let mut datum=Curve::new(Line,vec![p(100.,100.),p(400.,500.)]);datum.construction=true;
    let mut line=Curve::new(Line,vec![p(250.,300.),p(340.,420.)]);line.rule=Rule::Collinear;line.reference_id=Some(datum.id);line.dimension_expr=Some("150".into());line.construction=true;
    let mut circ=Curve::new(Circle,vec![p(250.,300.),p(275.,300.)]);circ.rule=Rule::TangentLeft;circ.reference_id=Some(datum.id);circ.dimension_expr=Some("50".into());
    let mut d=c.drawing.clone();d.curves=vec![datum,line,circ];c.change(d).unwrap();let n=p(-0.8,0.6);let u=p(0.6,0.8);let a=c.drawing.curves[0].pts[0];
    let offset=c.drawing.curves[2].pts[0]-a;assert!((offset.x*n.x+offset.y*n.y-25.).abs()<1e-8);let t=c.drawing.curves[2].pts[1]-a;assert!((t.x*n.x+t.y*n.y).abs()<1e-8);assert!((c.drawing.curves[1].measure()-150.).abs()<1e-8);
    let v=c.drawing.curves[1].pts[1]-c.drawing.curves[1].pts[0];assert!((v.x*u.y-v.y*u.x).abs()<1e-8);
    let mut bad=c.drawing.clone();bad.curves[2].reference_id=Some(Uuid::new_v4());assert!(c.change(bad).is_err());
    let mut bad=c.drawing.clone();bad.curves[1].rule=Rule::TangentLeft;assert!(c.change(bad).is_err());
    let mut bad=c.drawing.clone();bad.curves[2].dimension_expr=Some("0".into());assert!(c.change(bad).is_err());
    let mut d=c.drawing.clone();d.curves[1].construction=false;c.change(d).unwrap();assert!(c.profile().is_err(),"open collinear path cannot magically become a closed profile");
}

#[test]
fn r17g_real_sketch_intent_to_draft_body(){
    use crate::compact_ui_tests::{click,capture};
    use eng_qto::nrm2::{Kind,INTENT_KEY};
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(6000.,4000.)).unwrap();
    let id=a.cad.drawing.id;let name=a.cad.drawing.name.clone();click(&mut a,"NRM2 设计意向");click(&mut a,"11/2 · 平板");let i=a.cad.drawing.nrm2_intent.as_mut().unwrap();i.grade="C35/45".into();i.location="L01 Zone A".into();assert_eq!(i.kind,Kind::Slab);assert_eq!(a.cad.drawing.name,name);capture(&mut a,"R17G_zh_sketch_intent");a.ui_lang=UiLang::EnUs;capture(&mut a,"R17G_en_sketch_intent");a.ui_lang=UiLang::ZhCn;click(&mut a,"应用草图");
    click(&mut a,"拉伸");a.cad.depth=300.;capture(&mut a,"R17G_zh_extrude");let candidate=a.cad_preview().unwrap_or_else(||panic!("op {}; {:?}",a.cad.op.title(),a.cad.preview_error));assert_eq!(candidate.category,eng_bim::EntityCategory::BimSlab);assert!(candidate.name.contains("WS11/02"));assert!(a.doc.entities.is_empty());
    click(&mut a,"✓ 确认特征  Enter");let e=a.doc.entities[0].clone();assert_eq!(e.category,eng_bim::EntityCategory::BimSlab);assert_eq!(e.property_overrides["cad.source_sketch_id"],id.to_string());assert_eq!(e.property_overrides["cad.source_sketch_version"],"1");let intent:eng_qto::nrm2::Intent=serde_json::from_str(&e.property_overrides[INTENT_KEY]).unwrap();assert_eq!(intent.kind,Kind::Slab);assert!(e.classification.cbs().is_none());assert_eq!(eng_qto::measure_entity_exact(&e).net_volume_m3,dec!(7.2));assert_eq!(a.nrm2_schedule().measurement.pending.len(),1);capture(&mut a,"R17G_zh_body_draft");
    let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut restored=Cad::default();restored.restore(&doc);assert_eq!(restored.drawing.id,id);assert_eq!(restored.drawing.nrm2_intent,Some(intent));assert_eq!(doc.entities[0].id,e.id);
    let mut mat=seed::build_seed_project().property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-nrm2-slab".into();mat.name="C35/45 concrete only".into();mat.chemical.composition="Synthetic cement and aggregate only".into();a.doc.property_library.profiles.insert(mat.id.clone(),mat.clone());
    a.switch_module(ModuleId::Props);a.selected_id=Some(e.id);a.assign_material(e.id,mat.id.clone());let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].property_id,Some(mat.id.clone()));
    a.selected_tpl_idx=default_paired_templates().iter().position(|t|t.id=="tpl-nrm2-ws11-slab");a.preview_current_classification();capture(&mut a,"R17G_zh_04_classification");crate::compact_ui_tests::full_click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].classification.cbs().unwrap().cbs_code,"CBS-LOCAL.WS11-02");assert_eq!(a.doc.entities[0].id,e.id);
    a.switch_module(ModuleId::Qto);click(&mut a,"NRM2 工作项目复核");click(&mut a,"读取选中NRM2构件");a.nrm2_test_complete_design_review();click(&mut a,"预览NRM2映射");capture(&mut a,"R17G_zh_08_from_sketch");click(&mut a,"确认NRM2映射");
    let r=a.nrm2_schedule();assert!(r.measurement.pending.is_empty(),"{:?}",r.measurement.pending);assert_eq!(r.measurement.groups[0].bill_quantity_m3,dec!(7));assert_eq!(r.measurement.rows[0].physical_net_m3,dec!(7.2));assert_eq!(r.measurement.rows[0].entity_id,e.id);assert_eq!(a.doc.entities[0].property_overrides["cad.source_sketch_id"],id.to_string());

}

#[test]
fn r17n_real_beam_column_design_intent_and_classification(){
 use crate::compact_ui_tests::{click,capture,full_click};
 use eng_qto::nrm2::{Kind,INTENT_KEY};
 for (kind,l,w,h,choice,tpl,expected) in [
  (Kind::Beam,4000.,300.,600.,"11/2 · 水平梁","tpl-nrm2-ws11-beam",dec!(0.72)),
  (Kind::Column,400.,400.,3000.,"11/5 · 方柱","tpl-nrm2-ws11-column",dec!(0.48))
 ]{
  let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(l,w)).unwrap();let id=a.cad.drawing.id;
  click(&mut a,"NRM2 设计意向");click(&mut a,choice);let i=a.cad.drawing.nrm2_intent.as_mut().unwrap();i.grade="C35/45".into();i.location="L01 Zone A".into();assert_eq!(i.kind,kind);
  capture(&mut a,if kind==Kind::Beam{"R17N_zh_beam_intent"}else{"R17N_zh_column_intent"});click(&mut a,"应用草图");click(&mut a,"拉伸");a.cad.depth=h;capture(&mut a,if kind==Kind::Beam{"R17N_zh_beam_extrude"}else{"R17N_zh_column_extrude"});
  let c=a.cad_preview().unwrap_or_else(||panic!("op {} {:?}",a.cad.op.title(),a.cad.preview_error));assert_eq!(c.category,kind.category());assert!(c.name.contains(&format!("WS11/{:02}",kind.item())));assert!(a.doc.entities.is_empty());click(&mut a,"✓ 确认特征  Enter");
  let e=a.doc.entities[0].clone();assert_eq!(eng_qto::measure_entity_exact(&e).net_volume_m3,expected);assert_eq!(e.property_overrides["cad.source_sketch_id"],id.to_string());assert_eq!(serde_json::from_str::<eng_qto::nrm2::Intent>(&e.property_overrides[INTENT_KEY]).unwrap().kind,kind);
  let mut mat=seed::build_seed_project().property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-r17n-concrete".into();mat.name="C35/45 concrete only".into();mat.chemical.composition="Synthetic cement aggregate".into();a.doc.property_library.profiles.insert(mat.id.clone(),mat.clone());
  a.switch_module(ModuleId::Props);a.selected_id=Some(e.id);a.assign_material(e.id,mat.id.clone());let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].property_id,Some(mat.id.clone()));
  a.selected_tpl_idx=default_paired_templates().iter().position(|t|t.id==tpl);assert!(a.selected_tpl_idx.is_some());a.preview_current_classification();full_click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].id,e.id);assert!(a.doc.entities[0].classification.cbs().unwrap().cbs_code.contains(if kind==Kind::Beam{"02-BEAM"}else{"05-COL"}));
  a.switch_module(ModuleId::Qto);click(&mut a,"NRM2 工作项目复核");click(&mut a,"读取选中NRM2构件");a.nrm2_test_complete_design_review();click(&mut a,"预览NRM2映射");capture(&mut a,if kind==Kind::Beam{"R17N_zh_beam_concrete"}else{"R17N_zh_column_concrete"});click(&mut a,"确认NRM2映射");let r=a.nrm2_schedule();assert!(r.measurement.pending.is_empty(),"{:?}",r.measurement.pending);assert_eq!(r.measurement.rows[0].physical_net_m3,expected);assert_eq!(r.measurement.rows[0].measured_net_m3,expected);assert_eq!(r.measurement.rows[0].item,kind.item());assert_eq!(r.measurement.groups[0].bill_quantity_m3,Decimal::ONE);
  let (_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();assert_eq!(doc.entities[0].id,e.id);assert_eq!(eng_qto::nrm2::report(&doc.entities,&doc.property_library),r.measurement);
 }
}

#[cfg(test)]
impl EngCraftDesktopApp{
 pub(crate) fn r17r_test_add_alt_slab(&mut self,mat_id:&str)->Uuid{
  use crate::compact_ui_tests::{click,capture,full_click};
  self.switch_module(ModuleId::Sketch);self.cad.start(Rect);self.cad.place(p(5000.,0.)).unwrap();self.cad.place(p(7000.,3000.)).unwrap();click(self,"NRM2 设计意向");click(self,"11/2 · 平板");let i=self.cad.drawing.nrm2_intent.as_mut().unwrap();i.grade="C35/45".into();i.location="L01 Zone A".into();click(self,"应用草图");click(self,"拉伸");self.cad.depth=300.;capture(self,"R17R_zh_alt_model_preview");assert!(self.cad_preview().is_some());let n=self.doc.entities.len();click(self,"✓ 确认特征  Enter");assert_eq!(self.doc.entities.len(),n+1);let id=self.doc.entities.last().unwrap().id;assert_eq!(eng_qto::measure_entity_exact(self.doc.entities.last().unwrap()).net_volume_m3,dec!(1.8));
  self.switch_module(ModuleId::Props);self.selected_id=Some(id);self.assign_material(id,mat_id.into());let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(self,&ctx,"确认批配");self.selected_tpl_idx=default_paired_templates().iter().position(|t|t.id=="tpl-nrm2-ws11-slab");self.preview_current_classification();full_click(self,&ctx,"确认批配");self.switch_module(ModuleId::Qto);click(self,"NRM2 工作项目复核");click(self,"读取选中NRM2构件");self.nrm2_test_complete_alt_plain();click(self,"预览NRM2映射");click(self,"确认NRM2映射");assert!(self.nrm2_schedule().measurement.pending.is_empty());click(self,"NRM2 钢筋模板");self.selected_id=Some(id);click(self,"读取钢筋模板构件");self.nrm2_test_complete_alt_plain_formwork();click(self,"预览钢筋模板工项");click(self,"确认钢筋模板工项");assert!(self.nrm2_schedule().extra.pending.is_empty());id
 }
}

#[test]
fn r18a_actual_sketch_transform_buttons_preview_cancel_and_reopen(){
    use crate::compact_ui_tests::{full_click,capture,click};
    let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Rect);
    a.cad.place(p(1000.,0.)).unwrap();a.cad.place(p(1400.,200.)).unwrap();a.sidebar.pages[0]=1;
    let id=a.cad.drawing.curves[0].id;let doc=serde_json::to_value(&a.doc).unwrap();
    let before=a.cad.drawing.clone();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"草图变换");full_click(&mut a,&ctx,"移动草图对象");a.cad.selected=Some(0);a.cad.sketch_transform.delta=p(0.,0.);
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.sketch_transform_preview.is_none());assert!(a.cad.drawing==before);
    a.cad.sketch_transform.delta=p(1000.,-250.);
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.transform_sketch_preview_current());assert!(a.cad.drawing==before);
    capture(&mut a,"R18A_zh_move_preview");
    full_click(&mut a,&ctx,"草图变换");full_click(&mut a,&ctx,"复制草图对象");assert_eq!(a.cad.pending_edit,Some("移动草图对象"));
    assert!(a.cad.transform_sketch_preview_current());
    a.cad.sketch_transform.delta=p(1200.,-250.);assert!(!a.cad.transform_sketch_preview_current());
    assert!(a.cad.confirm_sketch_transform().is_err());assert!(a.cad.drawing==before);
    capture(&mut a,"R18A_zh_stale");
    full_click(&mut a,&ctx,"取消草图变换");assert!(a.cad.drawing==before);
    full_click(&mut a,&ctx,"草图变换");full_click(&mut a,&ctx,"移动草图对象");a.cad.selected=Some(0);a.cad.sketch_transform.delta=p(1000.,-250.);
    full_click(&mut a,&ctx,"预览草图变换");full_click(&mut a,&ctx,"确认草图变换");
    assert_eq!(a.cad.drawing.curves[0].id,id);assert_eq!(a.cad.drawing.curves[0].pts,vec![p(2000.,-250.),p(2400.,-50.)]);
    a.cad.history(false);assert!(a.cad.drawing==before);a.cad.history(true);
    a.cad.selected=Some(0);full_click(&mut a,&ctx,"草图变换");full_click(&mut a,&ctx,"旋转草图对象");a.cad.selected=Some(0);
    a.cad.sketch_transform.pivot=p(0.,0.);a.cad.sketch_transform.angle_deg=30.;
    full_click(&mut a,&ctx,"预览草图变换");capture(&mut a,"R18A_zh_rotate_preview");full_click(&mut a,&ctx,"确认草图变换");
    let r=&a.cad.drawing.curves[0];assert_eq!(r.id,id);assert_eq!(r.kind,Path);assert_eq!(r.pts.len(),5);
    assert!(near(r.pts[0],p(1857.0508075688772,783.4936490538902)));
    let own=Polygon::new(LineString(r.pts.clone()),vec![]).unsigned_area();assert!((own-80000.).abs()<1e-6);
    let region_area=a.cad.profile().unwrap().unsigned_area();println!("R18A rotated rect analytic path area {own:.12}, region clipping area {region_area:.12}");assert!((region_area-80000.).abs()<0.01);
    a.cad.selected=Some(0);full_click(&mut a,&ctx,"草图变换");full_click(&mut a,&ctx,"复制草图对象");a.cad.selected=Some(0);a.cad.sketch_transform.delta=p(2000.,0.);
    full_click(&mut a,&ctx,"预览草图变换");full_click(&mut a,&ctx,"确认草图变换");
    assert_eq!(a.cad.drawing.curves.len(),2);assert_ne!(a.cad.drawing.curves[1].id,id);
    assert!((a.cad.profile().unwrap().unsigned_area()-160000.).abs()<0.05);
    a.cad.start(Circle);a.cad.place(p(1000.,0.)).unwrap();a.cad.place(p(1100.,0.)).unwrap();a.cad.selected=Some(2);
    full_click(&mut a,&ctx,"草图变换");full_click(&mut a,&ctx,"草图圆周阵列");a.cad.selected=Some(2);
    a.cad.sketch_transform.pivot=p(0.,0.);a.cad.sketch_transform.angle_deg=90.;a.cad.sketch_transform.count=4;
    full_click(&mut a,&ctx,"预览草图变换");assert!(a.cad.transform_sketch_preview_current());assert_eq!(a.cad.drawing.curves.len(),3);
    capture(&mut a,"R18A_zh_array_preview");a.ui_lang=UiLang::EnUs;capture(&mut a,"R18A_en_array_preview");
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"Confirm sketch transform");
    assert_eq!(a.cad.drawing.curves.len(),6);
    let mut ids=std::collections::HashSet::new();for c in &a.cad.drawing.curves{assert!(ids.insert(c.id));}
    for (i,q) in [p(1000.,0.),p(0.,1000.),p(-1000.,0.),p(0.,-1000.)].into_iter().enumerate(){assert!(near(a.cad.drawing.curves[2+i].pts[0],q));assert!((a.cad.drawing.curves[2+i].measure()-200.).abs()<1e-8);}
    let area=160000.+4.*128.*0.5*100_f64.powi(2)*(TAU/128.).sin();let final_area=a.cad.profile().unwrap().unsigned_area();println!("R18A final clipping area {final_area:.12}");assert!((final_area-area).abs()<0.05);
    println!("R18A 2×80000 + 4×128-sided r100 circles = {area:.9} mm2");
    assert_eq!(serde_json::to_value(&a.doc).unwrap(),doc);a.ui_lang=UiLang::ZhCn;click(&mut a,"应用草图");
    assert!(!a.sketch_has_draft());assert_eq!(a.cad.drawing.version,1);capture(&mut a,"R18A_zh_applied");
    let data=pack_ecp_bundle(&a.export_snapshot()).unwrap();
    let (_,doc)=unpack_ecp_bundle(&data).unwrap();let mut reopened=Cad::default();reopened.restore(&doc);
    assert!(reopened.storage_error.is_none());
    assert_eq!(reopened.drawing.id,a.cad.drawing.id);assert_eq!(reopened.drawing.version,1);
    assert_eq!(reopened.drawing.curves.len(),a.cad.drawing.curves.len());
    for (x,y) in reopened.drawing.curves.iter().zip(&a.cad.drawing.curves){
        assert_eq!(x.id,y.id);assert_eq!(x.kind,y.kind);assert_eq!(x.rule,y.rule);assert_eq!(x.pts.len(),y.pts.len());
        for (u,v) in x.pts.iter().zip(&y.pts){assert!(len(*u-*v)<1e-8,"JSON floating roundtrip differs beyond 0.01nm");}
    }
    assert!((reopened.profile().unwrap().unsigned_area()-final_area).abs()<0.01);
    let output=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE").map(std::path::PathBuf::from);
    if let Some(dir)=&output{std::fs::write(dir.join("R18A_sketch.ecp"),data).unwrap();}
    // Export through File>Export, not a manually constructed DXF.
    a.switch_module(ModuleId::Features);a.export_dir=std::env::temp_dir().join(format!("engos-r18a-{}",Uuid::new_v4()));
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);
    full_click(&mut a,&ctx,"文件");full_click(&mut a,&ctx,"导出");full_click(&mut a,&ctx,"模型水平截面 DXF（源坐标）");
    assert_eq!(a.manager.report.as_ref().unwrap().0,"模型水平截面DXF导出");
    let file=a.export_dir.join("model_horizontal_sections.dxf");let raw=std::fs::read_to_string(&file).unwrap();
    let meta=raw.lines().filter_map(|s|s.strip_prefix("ENGOS_SECTION ")).map(|s|serde_json::from_str::<eng_interop::DxfSectionEvidence>(s).unwrap()).collect::<Vec<_>>();
    assert_eq!(meta.len(),6);assert_eq!(meta.iter().map(|m|m.segments).sum::<usize>(),520);assert!(meta.iter().all(|m|m.area_mm2.is_none()));
    capture(&mut a,"R18A_zh_dxf_export");
    if let Some(dir)=&output{std::fs::copy(file,dir.join("R18A_sketch.dxf")).unwrap();}
    std::fs::remove_dir_all(&a.export_dir).unwrap();
}
#[test]
fn r18a_transform_rejects_fixed_reference_duplicate_and_bad_inputs(){
    let mut c=Cad::default();c.append(Curve::new(Circle,vec![p(1000.,0.),p(1100.,0.)])).unwrap();
    c.selected=Some(0);c.sketch_transform=SketchTransform::default();c.sketch_transform.count=5;
    assert!(c.transform_sketch_candidate("草图圆周阵列").is_err());
    c.sketch_transform.count=4;c.sketch_transform.pivot=p(1000.,0.);assert!(c.transform_sketch_candidate("草图圆周阵列").is_err());
    c.sketch_transform.delta=p(f64::NAN,0.);assert!(c.transform_sketch_candidate("移动草图对象").is_err());
    c.sketch_transform.delta=p(1000.,0.);c.append(Curve::new(Circle,vec![p(2000.,0.),p(2100.,0.)])).unwrap();
    c.selected=Some(0);assert!(c.transform_sketch_candidate("复制草图对象").is_err());
    let mut d=c.drawing.clone();d.curves[0].rule=Rule::Fixed;c.change(d).unwrap();
    assert!(c.transform_sketch_candidate("移动草图对象").is_err());
    let mut c=Cad::default();c.append(Curve::new(Line,vec![p(0.,0.),p(1000.,0.)])).unwrap();
    c.append(Curve::new(Line,vec![p(1000.,0.),p(1000.,500.)])).unwrap();c.selected=Some(0);assert!(c.transform_sketch_candidate("移动草图对象").is_err());
}

#[test]
fn r24a_real_steel_intent_sketch_to_bq(){
 use crate::compact_ui_tests::{click,capture,full_click};
 use eng_qto::nrm2_steel as ws;
 let mut a=EngCraftDesktopApp::blank();a.switch_module(ModuleId::Sketch);a.cad.start(Rect);a.cad.place(p(0.,0.)).unwrap();a.cad.place(p(6000.,100.)).unwrap();let id=a.cad.drawing.id;let name=a.cad.drawing.name.clone();
 click(&mut a,"NRM2 设计意向");click(&mut a,"15 · 钢梁");let i=a.cad.drawing.steel_intent.as_mut().unwrap();i.grade="S355J2".into();i.location="L01 Zone A".into();assert_eq!(a.cad.drawing.name,name);capture(&mut a,"R24A_zh_intent");click(&mut a,"应用草图");click(&mut a,"拉伸");a.cad.depth=100.;capture(&mut a,"R24A_zh_model");assert_eq!(a.cad_preview().unwrap().category,EntityCategory::BimBeam);click(&mut a,"✓ 确认特征  Enter");let e=a.doc.entities[0].clone();assert_eq!(e.property_overrides["cad.source_sketch_id"],id.to_string());assert_eq!(serde_json::from_str::<ws::Intent>(&e.property_overrides[ws::INTENT_KEY]).unwrap().kind,ws::Kind::Beam);assert_eq!(eng_qto::measure_entity_exact(&e).net_volume_m3,dec!(0.06));
 let mat=seed::build_seed_project().property_library.get("mat-steel-s355").unwrap().clone();a.doc.property_library.profiles.insert(mat.id.clone(),mat.clone());a.switch_module(ModuleId::Props);a.selected_id=Some(e.id);a.assign_material(e.id,mat.id.clone());let ctx=egui::Context::default();install_solidworks_theme(&ctx);full_click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].property_id,Some(mat.id.clone()));
 a.selected_tpl_idx=default_paired_templates().iter().position(|t|t.id=="tpl-nrm2-ws15-beam");a.preview_current_classification();full_click(&mut a,&ctx,"确认批配");assert_eq!(a.doc.entities[0].classification.cbs().unwrap().cbs_code,"CBS-LOCAL.WS15-BEAM");assert_eq!(a.doc.entities[0].id,e.id);
 a.switch_module(ModuleId::Qto);click(&mut a,"NRM2 钢结构加工");click(&mut a,"读取WS15构件");a.steel_test_complete_review();click(&mut a,"预览WS15加工");capture(&mut a,"R24A_zh_sketch_to_review");click(&mut a,"确认WS15加工");let r=a.steel_report();assert!(r.pending.is_empty(),"{:?}",r.pending);assert_eq!(r.groups[0].bill_t,dec!(0.47));assert_eq!(r.rows[0].entity_id,e.id);assert_eq!(r.rows[0].physical_mass_kg,dec!(471));let(_,doc)=unpack_ecp_bundle(&pack_ecp_bundle(&a.export_snapshot()).unwrap()).unwrap();let mut restored=Cad::default();restored.restore(&doc);assert_eq!(restored.drawing.id,id);assert!(restored.drawing.steel_intent.is_some());assert_eq!(ws::report(&doc.entities,&doc.property_library),r);
}
