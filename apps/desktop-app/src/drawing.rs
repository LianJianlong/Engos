//! Model-linked A3 drawing. The screen, DXF and SVG use one list of paper-space primitives.
use super::*;
mod association;
mod issue;
mod geometry;
mod layout;
mod pdf;
mod paper;
mod techdraw;
use techdraw::{TechDrawSnapshot,TechDrawDraft};
use paper::{PaperFormat,PaperDraft};
use layout::{ViewLayout,LayoutDraft};
use geometry::PaperModel;
use issue::{IssueBook,IssueRecord};
pub(crate) use issue::has_live_entity_reference;
use association::{BoundVertex,ExactHit,ReviewDraft};
use egui::{pos2, vec2, Align2, Pos2, Rect};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
const ROWS: usize = 17;
const PEN: &str = "OUTLINE";
const DIM: &str = "DIMENSIONS";
const BORDER: &str = "BORDER";
const TEXT: &str = "NOTES";
const TABLE: &str = "TABLE";
const CENTER: &str = "CENTER";
const HATCH: &str = "HATCH";
const CUT: &str = "SECTION";
const BALL: &str = "BALLOONS";
const HIDDEN: &str = "HIDDEN";
fn mm(x: FixedLength) -> f32 {
    x.as_nm() as f32 / 1e6
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn short(s: &str, n: usize) -> String {
    let mut count = 0;
    let mut out = String::new();
    for c in s.chars() {
        count += if c.is_ascii() { 1 } else { 2 };
        if count > n {
            out.push('…');
            break;
        }
        out.push(c);
    }
    out
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
enum View {
    Top,
    Front,
    Right,
    Left,
    Back,
    Bottom,
    Section,
    SectionX, // YZ at fixed world X
    SectionY, // XZ at fixed world Y
    Detail,
    #[default]
    Blank,
}
impl View {
    fn label(self) -> &'static str {
        match self {
            Self::Top => "俯视图",
            Self::Front => "主视图",
            Self::Right => "右视图",
            Self::Left => "左视图",
            Self::Back => "后视图",
            Self::Bottom => "仰视图",
            Self::Section => "剖视 A-A",
            Self::SectionX => "竖向剖视 YZ",
            Self::SectionY => "竖向剖视 XZ",
            Self::Detail => "局部 B",
            Self::Blank => "空白",
        }
    }
    fn section(self)->bool{matches!(self,Self::Section|Self::SectionX|Self::SectionY)}
    fn vertical_section(self)->bool{matches!(self,Self::SectionX|Self::SectionY)}
    fn plan(self) -> bool {
        matches!(
            self,
            Self::Top | Self::Bottom | Self::Section | Self::Detail
        )
    }
    fn project(self, x: f32, y: f32, z: f32) -> Pos2 {
        match self {
            Self::Front | Self::SectionY => pos2(x, -z),
            Self::Right | Self::SectionX => pos2(y, -z),
            Self::Left => pos2(-y, -z),
            Self::Back => pos2(-x, -z),
            Self::Bottom => pos2(x, y),
            _ => pos2(x, -y),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
enum Tool {
    #[default]
    Select,
    Detail,
    Local,
    Section,
    Dim,
    Note,
    LeaderNote,
    Balloon,
    Tolerance,
    Datum,
    Center,
    Move,
}
impl Tool {
    fn hint(self) -> &'static str {
        match self {
            Self::Select => "单击构件选中 · 单击标注编辑 · 中键平移 · 滚轮缩放",
            Self::Detail => "在俯视图点选局部放大中心",
            Self::Local => "在俯视图点选局部剖面中心",
            Self::Section => "在主视图点击剖切高度",
            Self::Dim => "依次点取同一视图内的两个测量点，再点尺寸线位置",
            Self::Note => "在图纸上点击放置注释",
            Self::LeaderNote => "先选实际轮廓顶点，再选同一视图内的引线文字位置",
            Self::Balloon => "点选构件，再点序号位置",
            Self::Tolerance => "点选构件，再点公差框位置",
            Self::Datum => "点选构件，再点基准位置",
            Self::Center => "点选构件插入中心线",
            Self::Move => "点击标注的新位置",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Anchor {
    view: View,
    entity: Option<Uuid>,
    xy: [f32; 2],
    #[serde(default,skip_serializing_if="Option::is_none")]
    binding:Option<BoundVertex>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    kind: Tool,
    anchors: Vec<Anchor>,
    at: [f32; 2],
    text: String,
    axis: usize,
}
/// Keep older authored drawings on their original paper coordinate layout;
/// the cleaner frame is selected only for genuinely new sheets.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
enum FrameStyle{LegacyA3,ProfessionalA3}
fn legacy_frame_style()->FrameStyle{FrameStyle::LegacyA3}
fn legacy_views_inserted()->bool{true}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
struct SectionBasis{model_revision:u32,world_z_mm:f32,sources:Vec<(Uuid,String)>}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
struct VerticalSectionBasis{view:View,model_revision:u32,world_coordinate_mm:f32,sources:Vec<(Uuid,String)>}
fn source_basis(list:&[&EngineeringEntity])->Vec<(Uuid,String)>{
    let mut ids=list.iter().map(|e|(e.id,eng_bundle::model_geometry_sha256(e))).collect::<Vec<_>>();ids.sort_by_key(|x|x.0);ids
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Sheet {
    title: String,
    number: String,
    author: String,
    checker:String,
    date:String,
    #[serde(default="legacy_frame_style")]
    frame_style:FrameStyle,
    #[serde(default,skip_serializing_if="PaperFormat::is_a3")]
    paper_format:PaperFormat,
    #[serde(default,skip_serializing_if="Option::is_none")]
    techdraw:Option<TechDrawSnapshot>,
    #[serde(default="legacy_views_inserted")]
    views_inserted:bool,
    first: bool,
    extra: View,
    detail: [f32; 2],
    magnify: f32,
    local: bool,
    level: f32,
    #[serde(default,skip_serializing_if="Option::is_none")]
    section_basis:Option<SectionBasis>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    vertical_level:Option<f32>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    vertical_basis:Option<VerticalSectionBasis>,
    scale: f32,
    #[serde(default,skip_serializing_if="std::collections::BTreeMap::is_empty")]
    view_layouts:std::collections::BTreeMap<View,ViewLayout>,
    scope: Option<Uuid>,
    table: usize,
    page: usize,
    auto: bool,
    hidden: bool,
    marks: Vec<Mark>,
    changes: Vec<String>,
}
impl Default for Sheet {
    fn default() -> Self {
        Self {
            title:String::new(),
            number:String::new(),
            author:String::new(),
            checker:String::new(),
            date:String::new(),
            frame_style:FrameStyle::ProfessionalA3,
            paper_format:PaperFormat::A3,techdraw:None,
            views_inserted:false,
            first:false,
            extra: View::Blank,
            detail: [0.; 2],
            magnify: 3.,
            local: false,
            level: 2800.,
            section_basis:None,
            vertical_level:None,vertical_basis:None,
            scale: 0.,
            view_layouts:Default::default(),
            scope: None,
            table: 3,
            page: 0,
            auto: false,
            hidden: true,
            marks: vec![],
            changes: vec![],
        }
    }
}
const MAX_BOOK_SHEETS:usize=16;
const MAX_BOOK_ISSUE_BYTES:usize=32*1024*1024;
#[derive(Clone,Debug,Serialize,Deserialize)]
struct ArchivedSheet {sheet:Sheet,issue_book:IssueBook}
impl ArchivedSheet{
    fn id(&self)->Uuid{self.issue_book.id()}
    fn as_drawing(&self)->Drawing{Drawing{sheet:self.sheet.clone(),issue_book:self.issue_book.clone(),..Default::default()}}
}
#[derive(Default)]
pub(super) struct Drawing {
    sheet: Sheet,
    sheet_archive:Vec<ArchivedSheet>,
    book_mode:bool,
    delete_blank_candidate:Option<Uuid>,
    undo: Vec<Sheet>,
    redo: Vec<Sheet>,
    tool: Tool,
    anchors: Vec<Anchor>,
    anchor_revision:Option<u32>,
    replace_original:Option<Mark>,
    move_original:Option<Mark>,
    selected: Option<usize>,
    zoom: f32,
    pan: Vec2,
    note: String,
    datum: String,
    tolerance: f32,
    kind: usize,
    axis: usize,
    revision: String,
    message: String,
    group: usize,
    manual_dimensions:bool,
    review:Option<ReviewDraft>,
    replace_dimension:Option<usize>,
    issue_book:IssueBook,
    issue_error:Option<String>,
    issue_preview:Option<IssueRecord>,
    layout_draft:Option<LayoutDraft>,
    paper_draft:Option<PaperDraft>,
    techdraw_draft:Option<TechDrawDraft>,
    issue_purpose:String,
    issue_include_pdf:bool,
    manual_ack:bool,
    selected_issue:Option<usize>,
}
#[derive(Clone)]
enum Ink {
    Line(Pos2, Pos2),
    Circle(Pos2, f32),
    Arc(Pos2,f32,f32,f32), // paper-space center, radius, start angle, signed sweep
    Label(Pos2, f32, String),
}
struct Item {
    layer: &'static str,
    ink: Ink,
}
#[derive(Clone,Debug,Serialize)]
struct PaperEvidence{
    source_uuid:Uuid,source_sha256:String,model_revision:u32,view:String,basis:String,
    world_z_mm:Option<f32>,
    #[serde(skip_serializing_if="Option::is_none")]world_x_mm:Option<f32>,
    #[serde(skip_serializing_if="Option::is_none")]world_y_mm:Option<f32>,
    #[serde(skip_serializing_if="Option::is_none")] inclined_plane:Option<serde_json::Value>,
    uncropped_section_area_mm2:Option<f64>,paper_scale_denominator:f32,
    paper_window_mm:[f32;4],paper_center_mm:[f32;2],projected_center_world_mm:[f32;2],local_crop:bool,
}
#[derive(Default)]
struct Scene {
    paper:PaperFormat,
    items: Vec<Item>,
    views: Vec<FrameView>,
    hits: Vec<Hit>,
    labels: Vec<(Rect, usize)>,
    missing: usize,
    cropped: bool,
    source_revision:u32,
    stale_dimensions:Vec<usize>,
    stale_leaders:Vec<usize>,
    leader_evidence:Vec<serde_json::Value>,
    techdraw_evidence:Vec<serde_json::Value>,
    geometry_issues:Vec<String>,
    section_stale:bool,
    source_basis:Vec<(Uuid,String)>,
    evidence:Vec<PaperEvidence>,
}
struct Hit {
    view: View,
    id: Uuid,
    box_mm: Rect,
    lines: Vec<[Pos2; 2]>,
    exact:Option<ExactHit>,
}
#[derive(Clone, Copy)]
struct FrameView {
    kind: View,
    window: Rect,
    mid: Pos2,
    k: f32,
}
impl FrameView {
    fn paper(self, q: Pos2) -> Pos2 {
        self.window.center() + (q - self.mid) * self.k
    }
    fn model(self, q: Pos2) -> Pos2 {
        self.mid + (q - self.window.center()) / self.k
    }
}
fn clip(r: Rect, a: Pos2, b: Pos2) -> Option<[Pos2; 2]> {
    let d = b - a;
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for i in 0..2 {
        if d[i].abs() < 1e-7 {
            if a[i] < r.min[i] || a[i] > r.max[i] {
                return None;
            }
        } else {
            let x = (r.min[i] - a[i]) / d[i];
            let y = (r.max[i] - a[i]) / d[i];
            lo = lo.max(x.min(y));
            hi = hi.min(x.max(y));
        }
    }
    (hi > lo).then_some([a + d * lo, a + d * hi])
}
fn distance(q: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let d = b - a;
    q.distance(a + d * ((q - a).dot(d) / d.length_sq().max(1e-10)).clamp(0., 1.))
}
fn bounds(e: &EngineeringEntity, v: View) -> Rect {
    let (x, y, z) = (mm(e.origin.x), mm(e.origin.y), mm(e.origin.z));
    Rect::from_two_pos(
        v.project(x, y, z),
        v.project(
            x + mm(e.dims.length),
            y + mm(e.dims.width),
            z + mm(e.dims.height),
        ),
    )
}
fn outline(b: Rect) -> Vec<Pos2> {
    vec![
        b.left_top(),
        b.right_top(),
        b.right_bottom(),
        b.left_bottom(),
        b.left_top(),
    ]
}

impl Scene {
    fn line(&mut self, layer: &'static str, a: Pos2, b: Pos2) {
        if a.distance_sq(b) > 1e-8 {
            self.items.push(Item {
                layer,
                ink: Ink::Line(a, b),
            });
        }
    }
    fn dash(&mut self, layer: &'static str, a: Pos2, b: Pos2) {
        let d = (b - a).normalized();
        let mut t = 0.;
        let n = a.distance(b);
        while t < n {
            self.line(layer, a + d * t, a + d * (t + 2.2).min(n));
            t += 3.4;
        }
    }
    fn border(&mut self, layer: &'static str, b: Rect) {
        for w in outline(b).windows(2) {
            self.line(layer, w[0], w[1]);
        }
    }
    fn circle(&mut self, layer: &'static str, c: Pos2, r: f32) {
        self.items.push(Item {
            layer,
            ink: Ink::Circle(c, r),
        });
    }
    fn text(&mut self, layer: &'static str, c: Pos2, h: f32, t: impl Into<String>) {
        self.items.push(Item {
            layer,
            ink: Ink::Label(c, h, t.into().replace(['\n', '\r'], " ")),
        });
    }
    fn hatch(&mut self, win: Rect, paths: &[Vec<Pos2>]) {
        // Pair crossings across all loops, so islands and holes stay clear.
        let mut k = win.left() + win.top();
        while k < win.bottom() + win.right() {
            let mut cuts = vec![];
            for path in paths {
                for edge in path.windows(2) {
                    let a = edge[0];
                    let b = edge[1];
                    let (u, v) = (a.x + a.y, b.x + b.y);
                    if (u <= k) != (v <= k) {
                        cuts.push(a + (b - a) * ((k - u) / (v - u)));
                    }
                }
            }
            cuts.sort_by(|a, b| a.x.total_cmp(&b.x));
            for pair in cuts.chunks_exact(2) {
                if let Some([a, b]) = clip(win, pair[0], pair[1]) {
                    self.line(HATCH, a, b);
                }
            }
            k += 3.6;
        }
    }
    fn part(&mut self, frame: FrameView, e: &EngineeringEntity, model:&PaperModel, s: &Sheet) {
        let v=frame.kind;let win=frame.window;let b=bounds(e,v);
        let trace=if v.vertical_section(){match model.vertical_trace(v,s.vertical_level.unwrap_or(f32::NAN)){Ok(t)=>t,Err(err)=>{self.geometry_issues.push(format!("{} [{}]: {err}",e.name,e.id));return;}}}else{model.trace(v,s.level)};let mut lines=vec![];
        let paths=trace.paths.iter().map(|path|path.iter().map(|&q|frame.paper(q)).collect::<Vec<_>>()).collect::<Vec<_>>();
        if v.section(){self.hatch(win,&paths);}
        let mut unique=HashSet::new();
        for path in paths{
            for w in path.windows(2){
                if let Some([a,b])=clip(win,w[0],w[1]){
                    // Deduplicate coincident layer boundary edges on the sheet.
                    let mut key=[(a.x.to_bits(),a.y.to_bits()),(b.x.to_bits(),b.y.to_bits())];key.sort();
                    if unique.insert(key){self.line(if v.section(){CUT}else{PEN},a,b);lines.push([a,b]);}
                }
            }
        }
        if !lines.is_empty(){
            self.evidence.push(PaperEvidence{source_uuid:e.id,source_sha256:eng_bundle::model_geometry_sha256(e),model_revision:self.source_revision,view:format!("{v:?}"),basis:model.basis().into(),world_z_mm:(v==View::Section).then_some(s.level),world_x_mm:if v==View::SectionX{s.vertical_level}else{None},world_y_mm:if v==View::SectionY{s.vertical_level}else{None},inclined_plane:None,uncropped_section_area_mm2:trace.section_area_mm2,paper_scale_denominator:1./frame.k,paper_window_mm:[win.min.x,win.min.y,win.max.x,win.max.y],paper_center_mm:frame.window.center().into(),projected_center_world_mm:frame.mid.into(),local_crop:v==View::Detail||(v==View::Section&&s.local)});
            let exact=ExactHit::build(e,frame,&lines,s);
            self.hits.push(Hit{view:v,id:e.id,box_mm:b,lines,exact});
        }
    }
    fn frame(&self, v: View) -> Option<FrameView> {
        self.views.iter().copied().find(|f| f.kind == v)
    }
    fn point(&self, a: &Anchor) -> Option<Pos2> {
        if a.binding.is_some(){return self.exact_paper_point(a);}
        let v = self.frame(a.view)?;
        let q = if let Some(id) = a.entity {
            let b = self
                .hits
                .iter()
                .find(|h| h.id == id && h.view == a.view)?
                .box_mm;
            b.min + vec2(a.xy[0] * b.width(), a.xy[1] * b.height())
        } else {
            Pos2::from(a.xy)
        };
        Some(v.paper(q))
    }
    fn anchor(&self, point: Pos2, exact: bool) -> Option<Anchor> {
        if exact {return self.exact_anchor(point);}
        let f = self.views.iter().find(|v| v.window.contains(point))?;
        let mut best = None;
        let mut nearest = 3.0_f32;
        for hit in self.hits.iter().filter(|h| h.view == f.kind) {
            for &line in &hit.lines {
                let d = distance(point, line);
                if d < nearest {
                    nearest = d;
                    best = Some(hit);
                }
            }
        }
        let mut q = f.model(point);
        let xy = if let Some(h) = best {
            if exact {
                let v = h
                    .lines
                    .iter()
                    .flatten()
                    .min_by(|a, b| a.distance(point).total_cmp(&b.distance(point)))
                    .unwrap();
                if v.distance(point) < 3.0 {
                    q = f.model(*v);
                }
            }
            let b = h.box_mm;
            [
                (q.x - b.left()) / b.width().max(0.00001),
                (q.y - b.top()) / b.height().max(0.00001),
            ]
        } else {
            [q.x, q.y]
        };
        Some(Anchor {
            view: f.kind,
            entity: best.map(|h| h.id),
            xy,
            binding:None,
        })
    }
    fn balloon(&mut self, pt: Pos2, c: Pos2, idx: usize) {
        if c.distance(pt) > 3.5 {
            self.line(BALL, pt, c + (pt - c).normalized() * 3.5);
        }
        self.circle(BALL, c, 3.5);
        self.text(BALL, c, 2.5, idx.to_string());
    }
    fn leader_geometry(&self,m:&Mark)->Option<(Pos2,Pos2,Rect)> {
        if m.kind!=Tool::LeaderNote||m.anchors.len()!=1||self.stale_mark(m)||m.text.trim().is_empty()||m.text.chars().count()>60||m.text.chars().any(|c|c.is_control()){return None;}
        let a=m.anchors.first()?;let f=self.frame(a.view)?;let pt=self.exact_paper_point(a)?;let at=f.window.center()+Vec2::from(m.at);
        let label=Rect::from_center_size(at,vec2((m.text.chars().count() as f32*3.2).max(12.),7.));
        if !f.window.contains_rect(label)||!f.window.contains(pt)||label.expand(3.).contains(pt){return None;}
        Some((pt,at,label))
    }
    fn draw_mark(&mut self, m: &Mark, index: usize, list: &[&EngineeringEntity]) -> Option<()> {
        let mut at = Pos2::from(m.at);
        if let Some(first) = m.anchors.first() {
            at = self.frame(first.view)?.window.center() + at.to_vec2();
        }
        let mut label = Rect::from_center_size(at, vec2(12., 7.));
        if m.kind == Tool::Note {
            self.text(TEXT, at, 2.9, &m.text);
            label =
                Rect::from_center_size(at, vec2((m.text.chars().count() as f32 * 3.).max(12.), 7.));
        } else {
            let a = m.anchors.first()?;
            let f = self.frame(a.view)?;
            let pt = self.point(a)?;
            if !f.window.expand(0.1).contains(pt) {
                return None;
            }
            match m.kind {
                Tool::Dim => {
                    let b = self.point(m.anchors.get(1)?)?;
                    if !f.window.expand(0.1).contains(b) {
                        return None;
                    }
                    let d = b - pt;
                    let u = match m.axis {
                        1 => Vec2::X,
                        2 => Vec2::Y,
                        _ => d.normalized(),
                    };
                    let n = vec2(-u.y, u.x);
                    let distance=self.exact_distance(m).unwrap_or_else(||(d.dot(u).abs()/f.k) as f64);
                    if distance < 0.00001 {
                        return None;
                    }
                    let x = pt + n * (at - pt).dot(n);
                    let y = b + n * (at - b).dot(n);
                    let label_at=x+(y-x)*0.5-n*2.7;
                    if !f.window.expand(0.1).contains(x)||!f.window.expand(0.1).contains(y)||!f.window.expand(0.1).contains(label_at){return None;}
                    for (start, end) in [(pt, x), (b, y)] {
                        self.line(DIM, start, end);
                        self.line(DIM, end - (u + n) * 0.95, end + (u + n) * 0.95);
                    }
                    self.line(DIM, x, y);
                    at = x + (y - x) * 0.5 - n * 2.7;
                    let text=if m.anchors.iter().all(|a|a.binding.is_some()){format!("{distance:.2}")}
                        else if m.anchors.iter().all(|a|a.entity.is_none()){format!("手工 {distance:.2}")}
                        else{format!("~{distance:.2}")};
                    self.text(DIM, at, 2.7,text);
                    if self.stale_mark(m){self.text(TEXT,at+vec2(0.,-4.),2.5,"尺寸待复核");}
                    label = Rect::from_center_size(at, vec2(18., 6.));
                }
                Tool::LeaderNote => {
                    let (pt,at,r)=self.leader_geometry(m)?;label=r;
                    let edge=pos2(if pt.x<at.x{r.left()}else{r.right()},at.y);
                    let u=(edge-pt).normalized();let n=vec2(-u.y,u.x);
                    self.line(TEXT,pt,edge);for d in [-1.,1.]{self.line(TEXT,pt,pt+u*2.5+n*d);}
                    self.line(TEXT,r.left_bottom(),r.right_bottom());self.text(TEXT,at,2.9,&m.text);
                    self.leader_evidence.push(serde_json::json!({"index":index+1,"anchor":a,"paper_tip_mm":[pt.x,pt.y],"paper_label_mm":[at.x,at.y],"text":m.text,"basis":"exact projected contour vertex; not hidden-line solved"}));
                }
                Tool::Center => {
                    let r = self
                        .hits
                        .iter()
                        .find(|h| h.view == a.view && Some(h.id) == a.entity)?
                        .box_mm;
                    let c = f.paper(r.center());
                    let off = r.size() * f.k * 0.5 + vec2(2., 2.);
                    for d in [vec2(off.x, 0.), vec2(0., off.y)] {
                        if let Some([x, y]) = clip(f.window, c - d, c + d) {
                            self.dash(CENTER, x, y);
                        }
                    }
                    self.circle(CENTER, c, 1.1);
                    label = Rect::from_center_size(c, vec2(6., 6.));
                }
                Tool::Balloon => self.balloon(
                    pt,
                    at,
                    list.iter().position(|e| Some(e.id) == a.entity)? + 1,
                ),
                Tool::Datum | Tool::Tolerance => {
                    let width = if m.kind == Tool::Datum { 8. } else { 40. };
                    label = Rect::from_center_size(at, vec2(width, 7.));
                    let edge = pos2(
                        if pt.x < at.x {
                            label.left()
                        } else {
                            label.right()
                        },
                        at.y,
                    );
                    self.line(TEXT, pt, edge);
                    self.border(TEXT, label);
                    if m.kind == Tool::Datum {
                        for d in [-1.4, 1.4] {
                            self.line(TEXT, pt, pt + vec2(d, 2.));
                        }
                        self.line(TEXT, pt + vec2(-1.4, 2.), pt + vec2(1.4, 2.));
                        self.text(TEXT, at, 3., &m.text);
                    } else {
                        let parts: Vec<_> = m.text.split('|').collect();
                        for i in 0..3 {
                            self.text(
                                TEXT,
                                at + vec2([-13., 2., 15.][i], 0.),
                                2.55,
                                parts.get(i).copied().unwrap_or(""),
                            );
                        }
                        for dx in [-6., 10.] {
                            self.line(TEXT, at + vec2(dx, -3.5), at + vec2(dx, 3.5));
                        }
                        self.circle(TEXT, pt, 0.65);
                    }
                }
                _ => return None,
            }
        }
        self.labels.push((label, index));
        Some(())
    }
    fn table(&mut self, s: &Sheet, list: &[&EngineeringEntity]) {
        if s.table == 3 {
            return;
        }
        let x = self.paper.mm()[0]-102.;
        let y = 12.;
        let width = 90.;
        let n = if s.table == 2 {
            s.changes.len()
        } else {
            list.len()
        };
        let rows=s.table_rows();
        let pages = n.div_ceil(rows).max(1);
        let page = s.page.min(pages - 1);
        let start = page * rows;
        let count = n.saturating_sub(start).min(rows);
        let head = match s.table {
            1 => "工程量 / QTO",
            2 => "修订记录 / REV",
            _ => "构件明细 / BOM",
        };
        self.text(
            TABLE,
            pos2(x + 45., y + 5.),
            3.6,
            format!("{head}     {}/{}", page + 1, pages),
        );
        self.border(TABLE, rect(x, y, width, 20. + count as f32 * 11.));
        for row in 0..=count {
            let yy = y + 10. + row as f32 * 11.;
            self.line(TABLE, pos2(x, yy), pos2(x + width, yy));
        }
        let cols = if s.table == 2 {
            ["序", "版本与说明", ""]
        } else if s.table == 1 {
            ["序", "构件", "净量 m³"]
        } else {
            ["序", "构件", "材质 ID"]
        };
        for (i, xoff) in [5., 33., 72.].into_iter().enumerate() {
            self.text(TABLE, pos2(x + xoff, y + 15.), 2.75, cols[i]);
        }
        for row in 0..count {
            let i = start + row;
            let cy = y + 25.5 + row as f32 * 11.;
            self.text(TABLE, pos2(x + 5., cy), 2.6, (i + 1).to_string());
            if s.table == 2 {
                self.text(TABLE, pos2(x + 49., cy), 2.45, short(&s.changes[i], 48));
            } else {
                let e = list[i];
                let head = short(&e.name, 28);
                if let Some(prefix) = head.strip_suffix('…') {
                    let prefix = prefix
                        .rsplit_once(' ')
                        .map(|(a, _)| a)
                        .filter(|a| a.chars().count() > 10)
                        .unwrap_or(prefix);
                    self.text(TABLE, pos2(x + 33., cy - 1.6), 2.35, prefix);
                    self.text(
                        TABLE,
                        pos2(x + 33., cy + 1.6),
                        2.35,
                        short(e.name[prefix.len()..].trim_start(), 28),
                    );
                } else {
                    self.text(TABLE, pos2(x + 33., cy), 2.45, head);
                }
                let val = if s.table == 1 {
                    eng_qto::measurement_trace(e).ok().and_then(|v|v.physical_net_volume_m3).map(|v|format!("{v:.5}")).unwrap_or("REF / 未核".into())
                } else {
                    short(e.property_id.as_deref().unwrap_or("未分配"), 20)
                };
                self.text(TABLE, pos2(x + 72., cy), 2.35, val);
            }
        }
    }
    fn title_cell(&mut self,left:f32,top:f32,right:f32,bottom:f32,label:&str,value:&str,limit:usize){
        let x=(left+right)*0.5;
        self.text(TEXT,pos2(x,top+2.9),2.35,label);
        if !value.trim().is_empty(){self.text(TEXT,pos2(x,(top+bottom)*0.5+2.25),3.1,short(value,limit));}
    }
    fn professional_title(&mut self,s:&Sheet,project:&str,rev:u32,denom:f32){
        let index=self.items.len();
        let (left,right,top,bottom)=(216.,410.,242.,287.);
        self.border(BORDER,rect(left,top,right-left,bottom-top));
        for y in [253.,264.,275.]{self.line(BORDER,pos2(left,y),pos2(right,y));}
        for (x,y0,y1) in [(282.,242.,253.),(318.,253.,264.),(359.,253.,264.),
                         (271.,264.,275.),(326.,264.,275.),(271.,275.,287.),(357.,275.,287.)]{
            self.line(BORDER,pos2(x,y0),pos2(x,y1));
        }
        let has_views=s.views_inserted||s.extra!=View::Blank;
        let has_content=has_views||s.table!=3||!s.marks.is_empty();
        let project=if has_content{project}else{""};
        self.title_cell(216.,242.,282.,253.,"项目编号 / PROJECT",project,38);
        self.title_cell(282.,242.,410.,253.,"图名 / TITLE",&s.title,66);
        self.title_cell(216.,253.,318.,264.,"图号 / DRAWING NO.",&s.number,52);
        self.title_cell(318.,253.,359.,264.,"图幅 / SIZE",self.paper.label(),14);
        self.title_cell(359.,253.,410.,264.,"比例 / SCALE",&if has_views&&!s.view_layouts.is_empty()&&self.views.iter().any(|f|(1./f.k-denom).abs()>1e-4){"按图 / AS SHOWN".into()}else if has_views{format!("1:{denom:.2}")}else if s.scale>0.{format!("1:{:.2}",s.scale)}else{String::new()},24);
        self.title_cell(216.,264.,271.,275.,"制图 / DRAWN",&s.author,26);
        self.title_cell(271.,264.,326.,275.,"审核 / CHECKED",&s.checker,26);
        self.title_cell(326.,264.,410.,275.,"日期 / DATE",&s.date,34);
        self.title_cell(216.,275.,271.,287.,"模型修订 / REV",&if has_content{format!("R{rev}")}else{String::new()},26);
        self.title_cell(271.,275.,357.,287.,"投影 / PROJECTION",if has_views{if self.views.iter().any(|f|s.view_layouts.contains_key(&f.kind)){"独立布置 / INDEP."}else if s.first{"第一角投影"}else{"第三角投影"}}else{""},34);
        self.title_cell(357.,275.,410.,287.,"页次 / SHEET","1 / 1 · mm",26);
        let [w,h]=self.paper.mm();let delta=vec2(w-420.,h-297.);
        if delta!=Vec2::ZERO{for i in &mut self.items[index..]{match &mut i.ink{Ink::Line(a,b)=>{*a+=delta;*b+=delta;},Ink::Circle(a,_)|Ink::Arc(a,_,_,_)|Ink::Label(a,_,_)=>*a+=delta}}}
    }
    fn build(s: &Sheet, list: &[&EngineeringEntity], project: &str, rev: u32) -> Self {
        let mut scene = Self{paper:s.paper(),source_revision:rev,source_basis:source_basis(list),..Default::default()};
        let a = &mut scene;
        let professional=s.frame_style==FrameStyle::ProfessionalA3;
        if !professional&&!s.paper_format.is_a3(){a.geometry_issues.push("历史图框仅允许原A3幅面".into());}
        let [pw,ph]=a.paper.mm();
        let (xmin,ymin,xright,ybottom)=if professional{
            // A3 landscape, ample filing margin and a compact lower-right title block.
            a.border(BORDER,rect(20.,10.,pw-30.,ph-20.));
            (20.,10.,pw-10.,ph-55.)
        }else{
            // Legacy authored drawings retain the exact historical paper layout.
            a.border(BORDER,rect(7.,7.,406.,283.));
            a.border(BORDER,rect(9.,9.,402.,279.));
            (9.,9.,411.,256.)
        };
        let xmax=if s.table==3{xright}else{pw-105.};
        if s.table!=3{a.line(BORDER,pos2(xmax,ymin),pos2(xmax,ybottom));}
        let w=(xmax-xmin)/2.;
        let h=(ybottom-ymin)/2.;
        let cells=if !s.views_inserted{
            if s.first{[View::Blank,View::Blank,s.extra,View::Blank]}else{[View::Blank,s.extra,View::Blank,View::Blank]}
        }else if s.first{[View::Right,View::Front,s.extra,View::Top]}
        else{[View::Top,s.extra,View::Front,View::Right]};
        let mut models=vec![];
        let external=if let Some(td)=&s.techdraw{if list.len()!=1{a.geometry_issues.push("TechDraw来源范围已变化：仅支持原单一实际构件".into());None}else{match td.verified(list[0],rev,s){Ok(())=>Some((list[0],td)),Err(err)=>{a.geometry_issues.push(err);None}}}}else{None};
        if s.techdraw.is_none()&&cells.iter().any(|v|*v!=View::Blank){
            for e in list{
                match PaperModel::prepare(e){
                    Ok(m)=>models.push((*e,m)),
                    Err(err)=>a.geometry_issues.push(format!("{} [{}]: {err}",e.name,e.id)),
                }
            }
        }
        a.section_stale=(s.extra==View::Section&&(!s.level.is_finite()||s.section_basis.as_ref()!=Some(&SectionBasis{model_revision:rev,world_z_mm:s.level,sources:a.source_basis.clone()})))||(s.extra.vertical_section()&&s.vertical_level.is_none_or(|q|!q.is_finite()||s.vertical_basis.as_ref()!=Some(&VerticalSectionBasis{view:s.extra,model_revision:rev,world_coordinate_mm:q,sources:a.source_basis.clone()})));
        let bounds_for=|v:View|if let Some((e,td))=external{td.cut_bounds(e,v)}else{models.iter().fold(Rect::NOTHING,|r,(e,_)|r.union(bounds(e,v)))};
        let mut denom = 1.0_f32;
        for &v in &cells {
            if v != View::Blank {
                let b = bounds_for(v);
                denom = denom.max(b.width() / (w - 34.)).max(b.height() / (h - 32.));
            }
        }
        if s.scale > 0. {
            denom = s.scale;
        } else {
            let unit = 10_f32.powf(denom.log10().floor());
            denom = [1., 1.25, 1.5, 1.6, 2., 2.5, 3., 4., 5., 6., 8., 10.]
                .into_iter()
                .map(|v| v * unit)
                .find(|v| *v >= denom)
                .unwrap_or(denom.ceil());
        }
        for (idx, v) in cells.into_iter().enumerate() {
            if v == View::Blank {
                continue;
            }
            let x=xmin+w*(idx%2) as f32;
            let y=ymin+h*(idx/2) as f32;
            let win = rect(x + 5., y + 6., w - 10., h - 19.);
            let full = bounds_for(v);
            let detail = v == View::Detail || (v == View::Section && s.local);
            let layout=s.view_layouts.get(&v).filter(|l|l.valid()&&!detail);
            if s.view_layouts.contains_key(&v)&&layout.is_none()&&!detail{a.geometry_issues.push("投影视图独立布置参数无效".into());}
            let k = layout.map_or((if detail {s.magnify}else{1.})/denom,|l|1./l.scale);
            let mut mid = if detail {
                Pos2::from(s.detail)
            } else if full.is_finite() {
                full.center()
            } else {
                Pos2::ZERO
            };
            if let Some(l)=layout{mid-=Vec2::from(l.offset_mm)/k;}
            let f = FrameView {
                kind: v,
                window: win,
                mid,
                k,
            };
            if !detail
                && full.is_finite()
                && (!win.contains(f.paper(full.min)) || !win.contains(f.paper(full.max)))
            {
                a.cropped = true;
            }
            a.views.push(f);
            let mut extra=match v{View::Section=>format!("   Z={:.2} mm",s.level),View::SectionX=>format!("   X={:.2} mm",s.vertical_level.unwrap_or(f32::NAN)),View::SectionY=>format!("   Y={:.2} mm",s.vertical_level.unwrap_or(f32::NAN)),_=>String::new()};
            let inclined=s.techdraw.as_ref().and_then(|td|td.tilt(v));if let Some(angle)=inclined{let (base,coord)=match v{View::Section=>("XY · Z0",s.level),View::SectionX=>("YZ · X0",s.vertical_level.unwrap_or(f32::NAN)),_=>("XZ · Y0",s.vertical_level.unwrap_or(f32::NAN))};extra=format!(" {base}={coord:.2} mm  θ={angle:.2}°");}
            let label=if inclined.is_some(){"斜剖 / INCLINED A-A"}else{match v{View::Top=>"俯视 / TOP",View::Front=>"主视 / FRONT",View::Right=>"右视 / RIGHT",View::Left=>"左视 / LEFT",View::Back=>"后视 / BACK",View::Bottom=>"仰视 / BOTTOM",View::Section=>"水平剖视 / SECTION A-A",View::SectionX=>"竖向剖视 / YZ SECTION A-A",View::SectionY=>"竖向剖视 / XZ SECTION A-A",View::Detail=>"局部 / DETAIL B",View::Blank=>""}};
            a.text(
                TEXT,
                pos2(x + w / 2., y + h - 7.),
                3.1,
                format!("{}{}   1:{:.2}", label, extra, 1. / k),
            );
            let before = a.hits.len();
            if let Some((e,td))=external{a.techdraw_part(f,e,td,s);}else if s.techdraw.is_none(){for (e,m) in &models{a.part(f,e,m,s);}}
            if !a.geometry_issues.is_empty(){a.text(TEXT,pos2(win.center().x,win.top()+3.),2.6,"未核几何省略 / Unsupported omitted");}
            if v.section()&&a.section_stale{a.text(TEXT,pos2(win.center().x,win.top()+7.),2.6,"剖面待复核 / Section review required");}
            if a.hits.len() == before {
                a.text(TEXT, win.center(), 3., "无可见轮廓 / No verified outline");
            }
        }
        let tilt=s.techdraw.as_ref().and_then(|td|td.tilt(s.extra));
        if let Some((e,td))=external{if tilt.is_some(){if let Some((side,points))=td.cut_indicator(e,s.extra){if let Some(f)=a.frame(side){let [p,q]=points.map(|p|f.paper(p));if let Some([p,q])=clip(f.window,p,q){a.dash(CUT,p,q);a.text(CUT,p+vec2(-2.,-2.),3.,"A");a.text(CUT,q+vec2(2.,2.),3.,"A");}}}}}
        if s.extra == View::Section && tilt.is_none() {
            if let Some(f) = a.frame(View::Front) {
                let y = f.paper(pos2(0., -s.level)).y;
                if y >= f.window.top() && y <= f.window.bottom() {
                    a.dash(
                        CUT,
                        pos2(f.window.left() + 5., y),
                        pos2(f.window.right() - 5., y),
                    );
                    for x in [f.window.left() + 2., f.window.right() - 2.] {
                        a.text(CUT, pos2(x, y), 3., "A");
                    }
                }
            }
        }
        if s.extra.vertical_section()&&tilt.is_none(){if let (Some(f),Some(q))=(a.frame(View::Top),s.vertical_level){
            if s.extra==View::SectionX{let x=f.paper(pos2(q,0.)).x;if x>=f.window.left()&&x<=f.window.right(){a.dash(CUT,pos2(x,f.window.top()+5.),pos2(x,f.window.bottom()-5.));for y in [f.window.top()+2.,f.window.bottom()-2.]{a.text(CUT,pos2(x,y),3.,"A");}}}
            else{let y=f.paper(pos2(0.,-q)).y;if y>=f.window.top()&&y<=f.window.bottom(){a.dash(CUT,pos2(f.window.left()+5.,y),pos2(f.window.right()-5.,y));for x in [f.window.left()+2.,f.window.right()-2.]{a.text(CUT,pos2(x,y),3.,"A");}}}
        }}
        if s.extra == View::Detail || s.extra == View::Section && s.local {
            if let (Some(f), Some(sub)) = (a.frame(View::Top), a.frame(s.extra)) {
                let c = f.paper(sub.mid);
                let b = Rect::from_center_size(c, if s.view_layouts.is_empty(){sub.window.size()/s.magnify}else{sub.window.size()*(f.k/sub.k)});
                for w in outline(b).windows(2) {
                    if let Some([p, q]) = clip(f.window, w[0], w[1]) {
                        a.dash(CUT, p, q);
                    }
                }
                a.text(
                    CUT,
                    f.window.clamp(b.left_top()),
                    3.,
                    if s.extra == View::Detail { "B" } else { "A" },
                );
            }
        }
        if s.auto {
            if let Some(f) = a.frame(View::Top) {
                // Choose a nearby edge and distribute leaders in vertical order.
                let mut leaders = vec![];
                let rows=s.table_rows();let page = s.page.min(list.len().div_ceil(rows).max(1) - 1);
                for (i, e) in list.iter().enumerate().skip(page * rows).take(rows) {
                    if let Some(hit) = a.hits.iter().find(|h| h.view == View::Top && h.id == e.id) {
                        leaders.push((i, hit));
                    }
                }
                leaders
                    .sort_by(|(_, a), (_, b)| a.box_mm.center().x.total_cmp(&b.box_mm.center().x));
                let split = leaders.len().div_ceil(2);
                let mut placements = vec![];
                for (left, group) in [(true, &leaders[..split]), (false, &leaders[split..])] {
                    let mut edge = vec![];
                    for &(i, hit) in group {
                        let b = f.paper(hit.box_mm.center());
                        let goal = pos2(
                            if left {
                                f.window.left()
                            } else {
                                f.window.right()
                            },
                            b.y,
                        );
                        let pt = hit
                            .lines
                            .iter()
                            .map(|[a, b]| {
                                let d = *b - *a;
                                *a + d
                                    * ((goal - *a).dot(d) / d.length_sq().max(1e-10)).clamp(0., 1.)
                            })
                            .min_by(|p, q| p.distance_sq(goal).total_cmp(&q.distance_sq(goal)))
                            .unwrap();
                        edge.push((i, pt));
                    }
                    edge.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y));
                    let mut last = f.window.top() - 6.;
                    for (n, &(i, q)) in edge.iter().enumerate() {
                        let bottom = f.window.bottom() - 5. - (edge.len() - 1 - n) as f32 * 10.;
                        last = q.y.max(last + 10.).min(bottom);
                        placements.push((
                            q,
                            pos2(
                                if left {
                                    f.window.left() + 4.
                                } else {
                                    f.window.right() - 4.
                                },
                                last,
                            ),
                            i + 1,
                        ));
                    }
                }
                for (q, at, i) in placements {
                    a.balloon(q, at, i);
                }
            }
        }
        a.table(s, list);
        for (i, m) in s.marks.iter().enumerate() {
            if a.stale_mark(m){if m.kind==Tool::LeaderNote{a.stale_leaders.push(i);}else{a.stale_dimensions.push(i);}}
            if a.draw_mark(m, i, list).is_none() {
                a.missing += 1;
            }
        }
        if professional {
            a.professional_title(s,project,rev,denom);
            if s.marks.iter().any(|m|m.kind==Tool::Dim&&m.anchors.iter().any(|a|a.entity.is_some()&&a.binding.is_none())){
                a.text(TEXT,if a.paper.is_a3(){pos2(116.,283.)}else{a.footer_stamp()-vec2(0.,1.)},2.2,"~：旧式近似尺寸，请核对");
            }
        }else{
        a.border(BORDER, rect(9., 256., 402., 32.));
        for x in [193., 315.] {
            a.line(BORDER, pos2(x, 256.), pos2(x, 288.));
        }
        a.text(TEXT, pos2(101., 266.), 5.3, short(&s.title, 48));
        a.text(
            TEXT,
            pos2(101., 280.),
            3.,
            format!("{}   /   {} 个构件", short(project, 40), list.len()),
        );
        a.text(
            TEXT,
            pos2(254., 266.),
            3.6,
            format!("{}   ·   Rev {}", short(&s.number, 32), rev),
        );
        a.text(
            TEXT,
            pos2(254., 280.),
            3.,
            format!("制图  {}", short(&s.author, 36)),
        );
        a.text(
            TEXT,
            pos2(363., 266.),
            3.4,
            if !s.view_layouts.is_empty()&&a.views.iter().any(|f|(1./f.k-denom).abs()>1e-4){"A3 · 按图 / AS SHOWN · mm".into()}else{format!("A3   ·   1:{denom:.2}   ·   mm")},
        );
        if s.marks.iter().any(|m|m.kind==Tool::Dim&&m.anchors.iter().any(|a|a.entity.is_some()&&a.binding.is_none())){
            a.text(TEXT,pos2(101.,287.),1.8,"~：旧式近似尺寸，请核对");
        }
        a.text(
            TEXT,
            pos2(363., 280.),
            3.,
            if s.first {
                "第一角投影"
            } else {
                "第三角投影"
            },
        );
        }
        scene
    }
}

fn color(layer: &str) -> Color32 {
    match layer {
        CENTER | CUT => Color32::from_rgb(25, 104, 151),
        DIM | BALL => Color32::from_rgb(14, 101, 110),
        HATCH | HIDDEN => Color32::from_rgb(116, 139, 155),
        BORDER | TABLE => Color32::from_rgb(49, 77, 102),
        _ => Color32::from_rgb(30, 46, 61),
    }
}
fn thickness(layer: &str) -> f32 {
    match layer {
        PEN | CUT => 0.36,
        BORDER => 0.32,
        HATCH | HIDDEN => 0.14,
        _ => 0.21,
    }
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
impl Scene {
    fn svg(&self) -> String {
        let [w,h]=self.paper.mm();
        let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="white"/>"#);
        if !self.evidence.is_empty(){write!(s,"<metadata id=\"engos-paper-source\">{}</metadata>",xml(&serde_json::to_string(&self.evidence).unwrap())).unwrap();}
        if !self.leader_evidence.is_empty(){write!(s,"<metadata id=\"engos-linked-leaders\">{}</metadata>",xml(&serde_json::to_string(&self.leader_evidence).unwrap())).unwrap();}
        if !self.techdraw_evidence.is_empty(){write!(s,"<metadata id=\"engos-techdraw-source\">{}</metadata>",xml(&serde_json::to_string(&self.techdraw_evidence).unwrap())).unwrap();}
        for item in &self.items {
            let c = color(item.layer);
            let col = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
            let w = thickness(item.layer);
            match &item.ink{
 Ink::Line(a,b)=>writeln!(s,r#"<path d="M{} {}L{} {}" stroke="{col}" stroke-width="{w}"/>"#,a.x,a.y,b.x,b.y),
 Ink::Circle(c,r)=>writeln!(s,r#"<circle cx="{}" cy="{}" r="{r}" fill="none" stroke="{col}" stroke-width="{w}"/>"#,c.x,c.y),
 Ink::Arc(c,r,start,sweep)=>{let a=*c+vec2(start.cos(),start.sin())**r;let end=start+sweep;let b=*c+vec2(end.cos(),end.sin())**r;writeln!(s,r#"<path d="M{} {} A{r} {r} 0 {} {} {} {}" fill="none" stroke="{col}" stroke-width="{w}"/>"#,a.x,a.y,if sweep.abs()>std::f32::consts::PI{1}else{0},if *sweep>0.{1}else{0},b.x,b.y)},
 Ink::Label(a,h,t)=>writeln!(s,r#"<text x="{}" y="{}" fill="{col}" font-size="{h}" font-family="Microsoft YaHei, sans-serif" text-anchor="middle" dominant-baseline="central">{}</text>"#,a.x,a.y,xml(t)),
 }.unwrap();
        }
        s.push_str("</svg>");
        s
    }
    fn dxf(&self) -> String {
        let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n5\n2\n330\n0\n100\nAcDbSymbolTable\n70\n11\n");
        for (i, l) in [
            "0", PEN, DIM, BORDER, TEXT, TABLE, CENTER, HATCH, CUT, BALL, HIDDEN,
        ]
        .into_iter()
        .enumerate()
        {
            let handle = i + 16;
            writeln!(s, "0\nLAYER\n5\n{handle:X}\n330\n2\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS").unwrap();
        }
        s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        for ev in &self.evidence{writeln!(s,"999\nENGOS_PAPER_SOURCE {}",serde_json::to_string(ev).unwrap()).unwrap();}
        for ev in &self.leader_evidence{writeln!(s,"999\nENGOS_LINKED_LEADER {}",serde_json::to_string(ev).unwrap()).unwrap();}
        for ev in &self.techdraw_evidence{writeln!(s,"999\nENGOS_TECHDRAW_SOURCE {}",serde_json::to_string(ev).unwrap()).unwrap();}
        for (i, item) in self.items.iter().enumerate() {
            let handle = 256 + i;
            let layer = item.layer;
            match &item.ink{
 Ink::Line(a,b)=>writeln!(s,"0\nLINE\n5\n{handle:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbLine\n10\n{}\n20\n{}\n11\n{}\n21\n{}",a.x,self.paper.mm()[1]-a.y,b.x,self.paper.mm()[1]-b.y),
 Ink::Circle(c,r)=>writeln!(s,"0\nCIRCLE\n5\n{handle:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbCircle\n10\n{}\n20\n{}\n40\n{r}",c.x,self.paper.mm()[1]-c.y),
 Ink::Arc(c,r,start,sweep)=>{let end=start+sweep;let (a,b)=if *sweep>0.{(-end,-start)}else{(-start,-end)};writeln!(s,"0\nARC\n5\n{handle:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbCircle\n10\n{}\n20\n{}\n40\n{r}\n100\nAcDbArc\n50\n{}\n51\n{}",c.x,self.paper.mm()[1]-c.y,a.to_degrees().rem_euclid(360.),b.to_degrees().rem_euclid(360.))},
 Ink::Label(a,h,t)=>writeln!(s,"0\nTEXT\n5\n{handle:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbText\n10\n{}\n20\n{}\n40\n{}\n1\n{t}\n72\n1\n11\n{}\n21\n{}\n100\nAcDbText\n73\n2",a.x,self.paper.mm()[1]-a.y,h*0.82,a.x,self.paper.mm()[1]-a.y),
 }.unwrap();
        }
        s.push_str("0\nENDSEC\n0\nEOF\n");
        s
    }
}
impl Drawing {
    fn mark_pending(&self)->bool{!self.anchors.is_empty()||self.review.is_some()||self.replace_dimension.is_some()||(self.tool==Tool::Move&&self.selected.is_some())}
    pub(crate) fn has_pending_edit(&self)->bool{self.mark_pending()||self.issue_preview.is_some()||self.layout_draft.is_some()||self.paper_draft.is_some()||self.techdraw_draft.is_some()}
    pub(super) fn has_inserted_view(&self)->bool{self.sheet.views_inserted||self.sheet.extra!=View::Blank}
    pub(super) fn is_blank_sheet(&self)->bool{!self.has_inserted_view()&&self.sheet.table==3&&self.sheet.marks.is_empty()}
    pub(super) fn cancel_tool(&mut self) {
        self.set_tool(Tool::Select);
        self.issue_preview=None;
        self.layout_draft=None;self.paper_draft=None;self.techdraw_draft=None;
    }
    pub(super) fn restore(&mut self, doc: &ProjectDocument) {
        let (issue_book,mut issue_error)=IssueBook::load(&doc.drawing);
        let book_mode=doc.drawing.get("sheet_archive").is_some();
        let sheet_archive=if book_mode{match Self::load_archive(&doc.drawing,&issue_book){
            Ok(v)=>v,Err(e)=>{issue_error=Some(e);vec![]}
        }}else{vec![]};
        let sheet=if doc.drawing.is_null(){Sheet::default()}else{match serde_json::from_value(doc.drawing.clone()){Ok(s)=>s,Err(_)=>{issue_error=Some("图纸状态或图幅字段异常，禁止覆盖原档案".into());Sheet::default()}}};
        *self = Self {
            issue_book,issue_error,book_mode,sheet_archive,
            sheet,
            zoom: 1.,
            note: "安装前复核现场尺寸".into(),
            datum: "A".into(),
            tolerance: 0.2,
            ..Default::default()
        };
    }
    fn load_archive(raw:&serde_json::Value,active:&IssueBook)->Result<Vec<ArchivedSheet>,String>{
        if raw.get("issue_book").is_none(){return Err("图纸册缺少活动图纸身份".into());}
        let stored=raw.get("sheet_archive").ok_or("图纸册缺失")?;
        if stored.as_array().is_none_or(|a|a.len()>=MAX_BOOK_SHEETS){return Err("图纸册格式或数量异常".into());}
        let a:Vec<ArchivedSheet>=serde_json::from_value(stored.clone()).map_err(|e|e.to_string())?;
        if active.id().is_nil(){return Err("图纸身份异常".into());}
        let mut ids=HashSet::from([active.id()]);
        let mut bytes=active.issue_bytes();
        for s in &a{
            if s.id().is_nil()||!ids.insert(s.id()){return Err("图纸身份重复或异常".into());}
            s.issue_book.validate()?;
            bytes=bytes.saturating_add(s.issue_book.issue_bytes());
        }
        if bytes>MAX_BOOK_ISSUE_BYTES{return Err("图纸册冻结档案超过32 MiB".into());}Ok(a)
    }
    fn active_entry(&self)->ArchivedSheet{ArchivedSheet{sheet:self.sheet.clone(),issue_book:self.issue_book.clone()}}
    fn book_entries(&self)->Vec<ArchivedSheet>{let mut a=self.sheet_archive.clone();a.push(self.active_entry());a.sort_by_key(|s|s.id());a}
    fn book_refs(&self)->Vec<(&Sheet,&IssueBook)>{let mut a=self.sheet_archive.iter().map(|s|(&s.sheet,&s.issue_book)).collect::<Vec<_>>();a.push((&self.sheet,&self.issue_book));a.sort_by_key(|(_,b)|b.id());a}
    fn duplicate_numbers(&self)->bool{
        let mut seen=HashSet::new();
        self.book_refs().iter().any(|(s,_)|{let n=s.number.trim().to_ascii_lowercase();!n.is_empty()&&!seen.insert(n)})
    }
    fn book_issue_bytes(&self)->usize{self.issue_book.issue_bytes()+self.sheet_archive.iter().map(|s|s.issue_book.issue_bytes()).sum::<usize>()}
    fn book_label(s:&Sheet,id:Uuid)->String{format!("{} · {} [{}]",if s.number.trim().is_empty(){"—"}else{&s.number},if s.title.trim().is_empty(){"—"}else{&s.title},&id.simple().to_string()[..8])}
    fn empty_unissued(&self)->bool{self.sheet==Sheet::default()&&self.issue_book.records.is_empty()}
    fn load_active(&mut self,entry:ArchivedSheet){
        self.sheet=entry.sheet;self.issue_book=entry.issue_book;
        self.undo.clear();self.redo.clear();self.issue_preview=None;self.layout_draft=None;self.paper_draft=None;self.selected_issue=None;self.issue_purpose.clear();self.issue_include_pdf=false;self.manual_ack=false;
        self.delete_blank_candidate=None;self.reset_camera();self.set_tool(Tool::Select);
    }
    fn switch_sheet(&mut self,id:Uuid,doc:&mut ProjectDocument,drop_empty:bool)->Result<(),String>{
        if self.has_pending_edit()||self.issue_error.is_some(){return Err("请先完成或取消图纸候选；原候选保留".into());}
        if id==self.issue_book.id(){return Ok(());}
        if drop_empty&&!self.empty_unissued(){return Err("仅可移除未编辑且未冻结的空白图纸".into());}
        let i=self.sheet_archive.iter().position(|s|s.id()==id).ok_or("图纸身份不存在")?;
        let next=self.sheet_archive.remove(i);
        if !drop_empty{let existing=self.active_entry();self.sheet_archive.push(existing);}
        self.load_active(next);self.group=5;self.sync(doc);if drop_empty{Self::invalidate_drawing_steps(doc);}
        Ok(())
    }
    fn invalidate_drawing_steps(doc:&mut ProjectDocument){for i in [2,9]{if doc.workflow.steps[i]==eng_bundle::StepStatus::Done{doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;doc.workflow.needs_review[i]=true;}}}
    fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.review=None;
        self.replace_dimension=None;
        self.replace_original=None;
        self.move_original=if t==Tool::Move{self.selected.and_then(|i|self.sheet.marks.get(i)).cloned()}else{None};
        self.anchor_revision=None;
        self.anchors.clear();
        self.message.clear();
        if t != Tool::Move {
            self.selected = None;
        }
    }
    fn save_change(&mut self, old: Sheet, doc: &mut ProjectDocument) {
        if old != self.sheet {
            if self.issue_error.is_some(){self.sheet=old;self.message="发图档案完整性异常，禁止覆盖原档案".into();return;}
            self.issue_book.advance();
            if self.undo.len() >= 60 {
                self.undo.remove(0);
            }
            self.undo.push(old);
            self.redo.clear();
            self.sync(doc);
            Self::invalidate_drawing_steps(doc);
        }
    }
    fn sync(&self, doc: &mut ProjectDocument) {
        if self.issue_error.is_some(){return;}
        doc.drawing = serde_json::to_value(&self.sheet).unwrap_or_default();
        doc.drawing["issue_book"]=serde_json::to_value(&self.issue_book).expect("serializable issue book");
        if self.book_mode{doc.drawing["sheet_archive"]=serde_json::to_value(&self.sheet_archive).expect("serializable drawing book");}
        doc.updated_at = Utc::now();
    }
    pub(super) fn history(&mut self, redo: bool, doc: &mut ProjectDocument) {
        if self.has_pending_edit(){self.message="请先完成或取消图纸候选；原候选保留".into();return;}
        if self.issue_error.is_some(){self.message="发图档案完整性异常，禁止覆盖原档案".into();return;}
        let (a, b) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(next) = a.pop() {
            b.push(std::mem::replace(&mut self.sheet, next));
            self.set_tool(Tool::Select);
            self.issue_book.advance();
            self.sync(doc);
            Self::invalidate_drawing_steps(doc);
        }
    }
    fn list<'a>(
        &self,
        doc: &'a ProjectDocument,
        hidden: &HashSet<Uuid>,
        limit: usize,
    ) -> Vec<&'a EngineeringEntity> {
        doc.entities
            .iter()
            .take(limit)
            .filter(|e| !hidden.contains(&e.id) && self.sheet.scope.is_none_or(|id| e.id == id))
            .collect()
    }
    fn scene(&self, doc: &ProjectDocument, hidden: &HashSet<Uuid>, limit: usize) -> Scene {
        Scene::build(
            &self.sheet,
            &self.list(doc, hidden, limit),
            &doc.project_code,
            doc.revision,
        )
    }
    fn place(&mut self, scene: &Scene, p: Pos2) -> Result<Option<Uuid>, &'static str> {
        if self.review.is_some()||self.issue_preview.is_some()||self.layout_draft.is_some()||self.paper_draft.is_some()||self.techdraw_draft.is_some(){return Err("请先完成或取消图纸候选；原候选保留")}
        if self.issue_error.is_some()&&self.tool!=Tool::Select{return Err("发图档案完整性异常，禁止覆盖原档案")}
        if self.anchor_revision.is_some_and(|r|r!=scene.source_revision)||self.anchors.iter().any(|a|scene.stale(a)){return Err("取点来源已过期；候选保留，取消后重新取点")}
        if let Some(i)=self.replace_dimension{
            if self.sheet.marks.get(i)!=self.replace_original.as_ref()||self.replace_original.is_none(){return Err("原尺寸已变化；候选保留，取消后重新预览")}
        }
        let mut id = None;
        if self.tool == Tool::Select {
            self.selected = scene
                .labels
                .iter()
                .rev()
                .find(|(r, _)| r.expand(1.).contains(p))
                .map(|(_, i)| *i);
            if self.selected.is_none() {
                id = scene.anchor(p, false).and_then(|a| a.entity);
            }
            return Ok(id);
        }
        if self.tool == Tool::Move {
            if self.selected.and_then(|i|self.sheet.marks.get(i))!=self.move_original.as_ref()||self.move_original.is_none(){return Err("原标注已变化；候选保留，取消后重新预览")}
            if let Some(m) = self.selected.and_then(|i| self.sheet.marks.get_mut(i)) {
                let mut next=m.clone();next.at = match m.anchors.first().and_then(|a| scene.frame(a.view)) {
                    Some(f) => (p - f.window.center()).into(),
                    None => [p.x, p.y],
                };
                if next.kind==Tool::LeaderNote&&scene.leader_geometry(&next).is_none(){return Err("引线文字须位于同一视图且不覆盖锚点；原候选保留");}*m=next;
            }
            self.set_tool(Tool::Select);
            return Ok(None);
        }
        if matches!(self.tool, Tool::Section | Tool::Local | Tool::Detail) {
            let section = self.tool == Tool::Section;
            let kind = if section { View::Front } else { View::Top };
            let f = scene
                .frame(kind)
                .filter(|f| f.window.contains(p))
                .ok_or(if section {
                    "请在主视图内选取剖切高度"
                } else {
                    "请在俯视图内指定中心"
                })?;
            if section {
                self.sheet.level = -f.model(p).y;
            } else {
                self.sheet.detail = f.model(p).into();
            }
            self.sheet.local = self.tool == Tool::Local;
            self.sheet.extra=if self.tool==Tool::Detail{View::Detail}else{View::Section};
            if self.sheet.extra==View::Section{self.sheet.section_basis=Some(SectionBasis{model_revision:scene.source_revision,world_z_mm:self.sheet.level,sources:scene.source_basis.clone()});}
            self.set_tool(Tool::Select);
            return Ok(None);
        }
        let need = match self.tool {
            Tool::Dim => 2,
            Tool::Note => 0,
            _ => 1,
        };
        if self.anchors.len() < need {
            let a=if self.tool==Tool::Dim&&self.manual_dimensions{scene.manual_anchor(p)}
                else{scene.anchor(p,matches!(self.tool,Tool::Dim|Tool::LeaderNote))}
                .ok_or(if matches!(self.tool,Tool::Dim|Tool::LeaderNote){"请选择实际可见轮廓顶点；重叠时限制范围，任意位置须明确选手工尺寸"}else{"请在视图内取点"})?;
            if self.tool != Tool::Dim && a.entity.is_none() {
                return Err("请点击构件的轮廓线");
            }
            if let Some(first) = self.anchors.first() {
                if first.view != a.view {
                    return Err("两个测量点必须在同一视图");
                }
                let delta = scene.point(first).ok_or("测量起点失效")?
                    - scene.point(&a).ok_or("测量终点失效")?;
                let span = match self.axis {
                    1 => delta.x.abs(),
                    2 => delta.y.abs(),
                    _ => delta.length(),
                };
                if span < 0.0001 {
                    return Err("所选方向的测量长度为零");
                }
            }
            id = a.entity;
            if self.anchors.is_empty(){self.anchor_revision=Some(scene.source_revision);}
            self.anchors.push(a);
            if self.tool != Tool::Center {
                return Ok(id);
            }
        }
        let datum = short(self.datum.trim(), 3);
        let text = match self.tool {
            Tool::Note | Tool::LeaderNote => self.note.trim().to_owned(),
            Tool::Datum => datum,
            Tool::Tolerance => format!(
                "{}|{:.3}|{}",
                ["平面度", "垂直度", "平行度", "位置度", "圆度"][self.kind],
                self.tolerance,
                if matches!(self.kind, 0 | 4) {
                    ""
                } else {
                    &datum
                }
            ),
            _ => String::new(),
        };
        if matches!(self.tool, Tool::Note | Tool::LeaderNote | Tool::Datum) && text.is_empty() {
            return Err("请填写标注内容");
        }
        if self.tool==Tool::Dim&&self.anchors.first().and_then(|a|scene.frame(a.view)).is_none_or(|f|!f.window.contains(p)){
            return Err("尺寸线位置须在同一视图内");
        }
        let at = match self.anchors.first().and_then(|a| scene.frame(a.view)) {
            Some(f) => (p - f.window.center()).into(),
            None => [p.x, p.y],
        };
        let mark=Mark{kind:self.tool,anchors:self.anchors.clone(),at,text,axis:self.axis};
        if mark.kind==Tool::LeaderNote&&scene.leader_geometry(&mark).is_none(){return Err("引线文字须位于同一视图且不覆盖锚点；原候选保留");}
        let index=if let Some(i)=self.replace_dimension{
            let slot=self.sheet.marks.get_mut(i).ok_or("原尺寸已不存在")?;
            if slot.kind!=mark.kind||!matches!(mark.kind,Tool::Dim|Tool::LeaderNote){return Err("原标注已变化");}
            *slot=mark;i
        }else{self.sheet.marks.push(mark);self.sheet.marks.len()-1};
        self.set_tool(Tool::Select);
        self.selected=Some(index);
        Ok(id)
    }
    fn reset_camera(&mut self) {
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
    }
    fn canvas(
        &mut self,
        ui: &mut Ui,
        doc: &mut ProjectDocument,
        hidden: &HashSet<Uuid>,
        limit: usize,
        selected: &mut Option<Uuid>,
    ) {
        let scene = self.techdraw_preview(doc,hidden,limit).or_else(||self.layout_preview(doc,hidden,limit)).or_else(||self.paper_preview(doc,hidden,limit)).unwrap_or_else(||self.scene(doc, hidden, limit));
        ui.horizontal(|ui| {
            if crate::icons::action_button(ui,crate::icons::SwIcon::ZoomFit,"适配 F",true,false).clicked() {
                self.reset_camera();
            }
            for (t,k,ic) in [("缩小",0.8,SwIcon::ZoomOut),("放大",1.25,SwIcon::ZoomIn)] {
                if crate::icons::action_button(ui,ic,t,true,false).clicked() {
                    self.zoom = (self.zoom * k).clamp(0.5, 12.);
                }
            }
            ui.label(format!("{:.0}%", self.zoom * 100.));
            if crate::icons::action_button(ui,crate::icons::SwIcon::Undo,"撤销",!self.undo.is_empty(),false)
                .clicked()
            {
                self.history(false, doc);
            }
            if crate::icons::action_button(ui,crate::icons::SwIcon::Redo,"重做",!self.redo.is_empty(),false)
                .clicked()
            {
                self.history(true, doc);
            }
            if crate::icons::action_button(ui,crate::icons::SwIcon::TabFeatureTree,"选择 / Esc",true,false).clicked() {
                self.cancel_tool();
            }
        });
        let hint = if self.techdraw_draft.is_some(){"TechDraw候选：确认前不修改工作图".into()}else if self.paper_draft.is_some(){"图纸幅面候选：确认前不修改工作图".into()}else if self.layout_draft.is_some(){"独立视图布置候选：确认前不修改工作图".into()}else if !self.message.is_empty() {
            self.message.clone()
        } else if self.tool==Tool::Select&&self.is_blank_sheet(){
            if scene.paper.is_a3(){"空白 A3 图框 · 点击「标准三视图」插入模型视图，或打开视图调色板编辑标题栏".into()}else{"空白标准图框 · 明确插入模型视图或编辑标题栏".into()}
        } else if self.tool == Tool::LeaderNote {
            if self.anchors.is_empty(){"1/2 · 选取真实轮廓顶点".into()}else{"2/2 · 点击放置关联引线".into()}
        } else if self.tool == Tool::Dim {
            ["1/3 · 选取起点", "2/3 · 选取终点", "3/3 · 点击放置尺寸线"][self.anchors.len().min(2)]
                .into()
        } else {
            self.tool.hint().to_string()
        };
        ui.label(RichText::new(crate::localize::tr_message(ui.ctx(),hint)).color(SW_BLUE).size(12.));
        if !scene.geometry_issues.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("{} 个来源几何未核验，已省略；禁止正式出图",scene.geometry_issues.len())));}
        if scene.section_stale{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"剖切位置或来源已变化；须重新生成剖面"));}
        if !scene.stale_dimensions.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("{} 条关联尺寸来源变更 · 当前为复核预览，禁止正式出图",scene.stale_dimensions.len())));}
        if !scene.stale_leaders.is_empty(){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("{} 条关联引线来源变化，禁止正式出图；须重新取点",scene.stale_leaders.len())));}
        if scene.cropped || scene.missing > 0 {
            let msg=if crate::localize::english(ui.ctx()){format!("{}{} annotations outside views or missing references",if scene.cropped{"Drawing exceeds sheet frame; adjust scale · "}else{""},scene.missing)}else{format!("{}{} 条标注超出视图或缺少参照",if scene.cropped{"图形超出图框，请调整比例 · "}else{""},scene.missing)};ui.colored_label(SW_ERR,msg);
        }
        let (r, response) = ui.allocate_exact_size(
            ui.available_size().max(vec2(1., 1.)),
            Sense::click_and_drag(),
        );
        let paint = ui.painter_at(r);
        paint.rect_filled(r, 0., Color32::from_rgb(178, 192, 206));
        if !ui.ctx().wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {self.cancel_tool();}
            if response.secondary_clicked(){
                if self.has_pending_edit(){self.message="请先完成或取消图纸候选；原候选保留".into();}
                else{self.set_tool(Tool::Select);}
            }
            if ui.input(|i| i.key_pressed(egui::Key::F)) || response.middle_clicked() {
                self.reset_camera();
            }
            if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
                self.history(false, doc);
            }
            if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Y)) {
                self.history(true, doc);
            }
            if ui.input(|i| i.key_pressed(egui::Key::Delete)) && !self.has_pending_edit() {
                if let Some(i) = self.selected.take().filter(|i| *i < self.sheet.marks.len()) {
                    let old = self.sheet.clone();
                    self.sheet.marks.remove(i);
                    self.save_change(old, doc);
                }
            }
        }
        if response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Primary) && self.tool == Tool::Select
        {
            self.pan += response.drag_delta();
        }
        if let Some(pos) = response.hover_pos() {
            let factor = (ui.input(|i| i.raw_scroll_delta.y) * 0.0025).exp();
            if factor != 1. {
                let next = (self.zoom * factor).clamp(0.5, 12.);
                let delta = pos - r.center();
                self.pan = delta - (delta - self.pan) * (next / self.zoom);
                self.zoom = next;
            }
        }
        let size=scene.paper.mm();let k = ((r.width() - 20.) / size[0])
            .min((r.height() - 20.) / size[1])
            .max(0.01)
            * self.zoom;
        let page = Rect::from_center_size(r.center() + self.pan, Vec2::from(size) * k);
        let screen = |pt: Pos2| page.min + pt.to_vec2() * k;
        paint.rect_filled(
            page.translate(vec2(2., 3.)),
            0.,
            Color32::from_black_alpha(32),
        );
        paint.rect_filled(page, 0., Color32::WHITE);
        let draw = paint.with_clip_rect(page.intersect(r));
        for item in &scene.items {
            let ink = color(item.layer);
            let stroke = Stroke::new((k * thickness(item.layer)).max(0.65), ink);
            match &item.ink {
                Ink::Line(a, b) => {
                    draw.line_segment([screen(*a), screen(*b)], stroke);
                }
                Ink::Circle(p, r) => {
                    draw.circle_stroke(screen(*p), r * k, stroke);
                }
                Ink::Arc(c,r,start,sweep)=>{let n=((sweep.abs()*r*k/3.).ceil()as usize).clamp(12,512);let pts=(0..=n).map(|i|{let a=start+sweep*i as f32/n as f32;screen(*c+vec2(a.cos(),a.sin())**r)}).collect();draw.add(egui::Shape::line(pts,stroke));}
                Ink::Label(p, h, t) => {
                    draw.text(
                        screen(*p),
                        Align2::CENTER_CENTER,
                        t,
                        egui::FontId::proportional((h * k).max(2.)),
                        ink,
                    );
                }
            }
        }
        if let Some(i) = self.selected {
            if let Some((b, _)) = scene.labels.iter().find(|(_, idx)| *idx == i) {
                draw.rect_stroke(
                    Rect::from_min_max(screen(b.min), screen(b.max)).expand(2.),
                    1.,
                    Stroke::new(1.0_f32, SW_BLUE),
                );
            }
        }
        for a in &self.anchors {
            if let Some(q) = scene.point(a) {
                draw.circle_filled(screen(q), 3., SW_BLUE);
            }
        }
        if let Some(mouse) = response.hover_pos().filter(|m| page.contains(*m)) {
            let pt = ((mouse - page.min) / k).to_pos2();
            let snap=if self.tool==Tool::Dim&&self.manual_dimensions{scene.manual_anchor(pt)}else{scene.anchor(pt,matches!(self.tool,Tool::Dim|Tool::LeaderNote))};
            if self.tool != Tool::Select {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if let Some(a) = snap.as_ref() {
                if let Some(id) = a.entity {
                    if let Some(hit) = scene.hits.iter().find(|h| h.id == id && h.view == a.view) {
                        for [a, b] in &hit.lines {
                            draw.line_segment(
                                [screen(*a), screen(*b)],
                                Stroke::new(1.35_f32, SW_BLUE),
                            );
                        }
                    }
                    if let Some(q) = scene.point(a) {
                        draw.circle_stroke(screen(q), 4., Stroke::new(1.5_f32, SW_BLUE));
                    }
                }
            }
            if let Some(a) = self.anchors.last().and_then(|a| scene.point(a)) {
                draw.line_segment([screen(a), mouse], Stroke::new(1.0_f32, SW_BLUE));
            }
            if response.clicked() && self.layout_draft.is_none()&&self.paper_draft.is_none() {
                let old = self.sheet.clone();
                self.message.clear();
                match self.place(&scene, pt) {
                    Ok(Some(id)) => *selected = Some(id),
                    Err(msg) => self.message = msg.into(),
                    _ => {}
                }
                self.save_change(old, doc);
                ui.ctx().request_repaint();
            }
        }
    }
}

impl EngCraftDesktopApp {
    fn sheet_edit(&mut self, group: usize, tool: Tool) {
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.notify("请先完成或取消图纸候选；原候选保留",true);return;}
        self.vp.mode = ViewportMode::Drawing2D;
        self.drawing.group = group;
        self.drawing.set_tool(tool);
        self.task_tab=TaskTab::None;self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;
    }
    pub(super) fn insert_standard_views(&mut self)->bool{
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.notify("请先完成或取消图纸候选；原候选保留",true);return false;}
        if self.drawing.list(&self.doc,&self.hidden_ids,self.rollback_limit).is_empty(){
            self.drawing.message="没有可见模型可插入。请先建模或选择图纸范围。".into();
            self.notify("没有可见模型可插入，空白图框保持不变",true);
            return false;
        }
        let old=self.drawing.sheet.clone();
        self.sheet_edit(0,Tool::Select);
        self.drawing.sheet.views_inserted=true;
        self.drawing.sheet.extra=View::Blank;
        self.drawing.sheet.section_basis=None;
        self.drawing.sheet.scale=0.;
        self.drawing.sheet.view_layouts.clear();
        self.drawing.reset_camera();
        self.drawing.save_change(old,&mut self.doc);
        true
    }
    fn new_blank_sheet(&mut self){
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.notify("请先完成或取消图纸候选；原候选保留",true);return;}
        if self.drawing.issue_error.is_some(){self.notify("发图档案完整性异常，禁止覆盖原档案",true);return;}
        if self.drawing.sheet_archive.len()+1>=MAX_BOOK_SHEETS{self.notify("图纸册达16张上限，原图纸保留",true);return;}
        let existing=self.drawing.active_entry();self.drawing.sheet_archive.push(existing);
        self.drawing.book_mode=true;
        self.drawing.load_active(ArchivedSheet{sheet:Sheet::default(),issue_book:IssueBook::default()});
        self.drawing.group=5;
        self.drawing.sync(&mut self.doc);
        Drawing::invalidate_drawing_steps(&mut self.doc);
        self.task_tab=TaskTab::ViewPalette;
        self.drawing.message="已新建独立空白图纸；原图保留于图纸册。".into();
    }
    pub(super) fn drawing_ribbon(&mut self,ui:&mut Ui){
        let pending=self.drawing.has_pending_edit();let blocked=pending||self.proposal_has_pending();
        if pending{ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"图纸候选待处理"));}
        else if blocked{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"先确认或取消建模候选"));}
        ui.add_enabled_ui(!blocked,|ui|self.drawing_ribbon_commands(ui));
    }
    fn drawing_ribbon_commands(&mut self, ui: &mut Ui) {
        let mut reset=false;
        sw_ribbon_flyout_btn(ui,"drawing_new",SwIcon::NewDoc,"新建图纸",false,false,|ui|{
            ui.label(crate::localize::tr(ui.ctx(),"新建独立A3图纸，原图保留；图纸册可切换。"));
            if crate::icons::action_button(ui,SwIcon::NewDoc,"确认新建空白图框",true,false).clicked(){reset=true;ui.close_menu();}
        });
        if reset{self.new_blank_sheet();}
        let mut old=self.drawing.sheet.clone();
        let mut btn = |i, title: &str, active, _tip: &str| {
            sw_ribbon_btn(ui, i, title, active).clicked()
        };
        if btn(
            SwIcon::DrawingSheet,
            "标准三视图",
            self.vp.mode == ViewportMode::Drawing2D && self.drawing.sheet.views_inserted && self.drawing.sheet.extra==View::Blank,
            "显式插入/恢复标准三视图与自动比例，保留标注",
        ) {
            self.insert_standard_views();
            old=self.drawing.sheet.clone(); // Already recorded the explicit insertion.
        }
        if btn(
            SwIcon::ProjectedView,
            "投影视图",
            false,
            "切换第一角 / 第三角，并在调色板选择辅助投影",
        ) {
            self.sheet_edit(0, Tool::Select);
            self.drawing.sheet.first = !self.drawing.sheet.first;
        }
        if btn(SwIcon::DrawingSheet,"图纸幅面",false,"选择标准A系列横向幅面，再预览确认"){self.begin_paper_change();}
        if btn(SwIcon::Move,"独立视图布置",false,"独立比例和纸面偏移预览确认"){self.begin_view_layout();}
        if btn(SwIcon::TechDrawKernel,"FreeCAD TechDraw真实投影",self.drawing.sheet.techdraw.is_some(),"实际FreeCAD可见隐藏图线和剖切"){self.begin_techdraw();}
        if btn(
            SwIcon::SectionCut,
            "剖面视图",
            self.drawing.tool == Tool::Section,
            "在主视图取高度，或输入 Z 后生成剖面",
        ) {
            self.sheet_edit(1, Tool::Section);
        }
        if btn(
            SwIcon::DetailCircleView,
            "局部视图",
            self.drawing.tool == Tool::Detail,
            "在俯视图点击放大中心",
        ) {
            self.sheet_edit(1, Tool::Detail);
        }
        if btn(
            SwIcon::QuadViews,
            "3D四视图",
            self.vp.mode == ViewportMode::QuadView3D,
            "切换模型四视图，保留图纸",
        ) {
            self.drawing.set_tool(Tool::Select);
            self.task_tab = TaskTab::None;
            self.vp.mode = ViewportMode::QuadView3D;
        }
        for (t, icon, name) in [
            (Tool::Dim, SwIcon::SmartDimension, "智能尺寸"),
            (Tool::Note, SwIcon::NoteAnnotation, "注释"),
            (Tool::LeaderNote, SwIcon::LinkedLeader, "关联引线"),
            (Tool::Balloon, SwIcon::BalloonCallout, "零件序号"),
            (Tool::Tolerance, SwIcon::GdtTolerance, "形位公差"),
            (Tool::Datum, SwIcon::DatumFeature, "基准特征"),
            (Tool::Center, SwIcon::CenterlineMark, "中心线"),
        ] {
            if btn(icon, name, self.drawing.tool == t, t.hint()) {
                self.sheet_edit(2, t);
            }
        }
        if btn(
            SwIcon::CostingBoq,
            "表格",
            self.drawing.group==3&&self.left_pane_visible,
            "图纸明细表、算量表及修订记录",
        ) {
            self.sheet_edit(3, Tool::Select);
        }
        if btn(
            SwIcon::ViewPaletteIcon,
            "视图调色板",
            self.left_pane_visible&&self.left_tab==LeftTab::PropertyMgr,
            "打开或收起图纸设置",
        ) {
            if self.left_pane_visible&&self.left_tab==LeftTab::PropertyMgr {
                self.left_pane_visible=false;
            } else {
                self.sheet_edit(0, Tool::Select);
            }
        }
        if btn(
            SwIcon::ExportArrow,
            "导出DXF",
            false,
            "导出当前 A3 图纸，图纸空间单位为 mm",
        ) {
            self.export_sheet(false);
        }
        // Release the toolbar closure before opening a distinct PDF export group.
        drop(btn);
        sw_ribbon_flyout_btn(ui,"drawing_pdf",SwIcon::Print,"PDF图纸",false,false,|ui|{
            if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出当前图纸PDF",true,false).clicked(){self.export_drawing_pdf(false);}
            if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出图纸册PDF",true,false).clicked(){self.export_drawing_pdf(true);}
        });
        let mut btn = |i, title: &str, active, _tip: &str| {sw_ribbon_btn(ui, i, title, active).clicked()};
        if btn(
            SwIcon::ViewCubeIcon,
            "返回3D",
            false,
            "返回特征模块，不丢失图纸",
        ) {
            self.switch_module(ModuleId::Features);
            if self.active_module==ModuleId::Features{self.vp.mode = ViewportMode::Single3D;}
        }
        self.drawing.save_change(old, &mut self.doc);
    }
    pub(super) fn export_sheet(&mut self, svg: bool) {
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){self.drawing.message="存在待确认候选，未写入文件；先完成或取消".into();self.notify(self.drawing.message.clone(),true);return;}
        let scene = self
            .drawing
            .scene(&self.doc, &self.hidden_ids, self.rollback_limit);
        let issues=self.check_sheet_scene(&scene);
        if !issues.is_empty(){
            self.drawing.message="出图检查未通过，未写入文件。请先复核标注或来源。".into();
            self.show_report("工程图导出前检查",format!("未写入文件。请修复后重新导出。\n{}",issues.join("\n")));
            return;
        }
        let data = if svg { scene.svg() } else { scene.dxf() };
        let ext=if svg{"svg"}else{"dxf"};
        let paper=self.drawing.sheet.paper().label();let filename=if self.drawing.book_mode{format!("drawing_{}_{paper}.{ext}",self.drawing.issue_book.id().simple())}else{format!("drawing_{paper}.{ext}")};
        self.save_export_file(&filename,data.as_bytes());
        if let Some((msg, _)) = &self.status_toast {
            self.drawing.message = msg.clone();
        }
    }
    pub(super) fn drawing_palette(&mut self, ui: &mut Ui) {
        if self.drawing.has_pending_edit(){self.drawing_pending_panel(ui);return;}
        if self.proposal_has_pending(){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"先确认或取消建模候选"));return;}
        let old = self.drawing.sheet.clone();
        let mut repair=None;
        let mut review_action=None;
        let mut inspect=false;
        let mut export = None;
        let mut save = false;
        let mut issue_action=None;
        let mut book_switch=None;let mut book_new=false;let mut book_drop=false;let mut true_section=false;
        let current_issue_source=if self.drawing.group==4{self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit)}else{String::new()};
        let d = &mut self.drawing;
        let nodes=[crate::compact_ui::TreeEntry::new(0,"图纸",SwIcon::TreeFolder),crate::compact_ui::TreeEntry::new(1,"剖面 / 局部",SwIcon::SectionCut),crate::compact_ui::TreeEntry::new(2,"标注",SwIcon::QtoMeasure),crate::compact_ui::TreeEntry::new(3,"表格",SwIcon::CostingBoq),crate::compact_ui::TreeEntry::new(4,"发图记录",SwIcon::ExportArrow),crate::compact_ui::TreeEntry::new(5,"图纸册",SwIcon::TreeFolder)];
        if crate::compact_ui::tree(ui,"工程图",&nodes,&mut d.group){d.set_tool(Tool::Select);}

        ui.separator();
        match d.group {
            0 => {
                let [w,h]=d.sheet.paper().mm();if d.sheet.paper().is_a3(){ui.strong(crate::localize::tr(ui.ctx(),"A3 横向 · 420 × 297 mm"));}else{ui.strong(format!("{} · {} · {w} × {h} mm",d.sheet.paper().label(),crate::localize::tr(ui.ctx(),"横向图幅")));}
                ui.label(crate::localize::tr(ui.ctx(),"图名"));
                ui.add(egui::TextEdit::singleline(&mut d.sheet.title).char_limit(36));
                ui.label(crate::localize::tr(ui.ctx(),"图号 / 制图人"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut d.sheet.number)
                            .desired_width(112.)
                            .char_limit(24),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut d.sheet.author)
                            .desired_width(100.)
                            .char_limit(18)
                            .hint_text(crate::localize::tr(ui.ctx(),"制图人")),
                    );
                });
                if d.sheet.frame_style==FrameStyle::ProfessionalA3{
                    ui.horizontal(|ui|{
                        ui.label(crate::localize::tr(ui.ctx(),"审核"));
                        ui.add(egui::TextEdit::singleline(&mut d.sheet.checker).desired_width(85.).char_limit(24));
                        ui.label(crate::localize::tr(ui.ctx(),"日期"));
                        ui.add(egui::TextEdit::singleline(&mut d.sheet.date).desired_width(90.).char_limit(20));
                    });
                }
                ui.small(if d.sheet.views_inserted{crate::localize::tr(ui.ctx(),"标准视图：已插入")}else{crate::localize::tr(ui.ctx(),"标准视图：未插入")});
                ui.separator();
                let scope = d
                    .sheet
                    .scope
                    .and_then(|id| self.doc.entities.iter().find(|e| e.id == id))
                    .map(|e| e.name.as_str())
                    .unwrap_or(crate::localize::tr(ui.ctx(),"全部可见构件"));
                egui::ComboBox::from_id_salt("drawing-scope")
                    .selected_text(short(scope, 26))
                    .width(220.)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.sheet.scope, None, crate::localize::tr(ui.ctx(),"全部可见构件"));
                        for e in self
                            .doc
                            .entities
                            .iter()
                            .take(self.rollback_limit)
                            .filter(|e| !self.hidden_ids.contains(&e.id))
                        {
                            ui.selectable_value(&mut d.sheet.scope, Some(e.id), &e.name);
                        }
                    });
                if crate::icons::action_button(ui,crate::icons::SwIcon::EyeVisible,"仅显示当前选中构件",true,false).clicked() {
                    d.sheet.scope = self.selected_id;
                }
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.sheet.first, false, crate::localize::tr(ui.ctx(),"第三角投影"));
                    ui.selectable_value(&mut d.sheet.first, true, crate::localize::tr(ui.ctx(),"第一角投影"));
                });
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(d.sheet.scale == 0., crate::localize::tr(ui.ctx(),"自动比例"))
                        .clicked()
                    {
                        d.sheet.scale = 0.;
                    }
                    ui.label("1 :");
                    ui.add(
                        egui::DragValue::new(&mut d.sheet.scale)
                            .range(0.0..=100000.)
                            .speed(1.),
                    );
                });

                if let Some(td)=&d.sheet.techdraw{ui.small(td.label());ui.checkbox(&mut d.sheet.hidden,crate::localize::tr(ui.ctx(),"显示TechDraw隐藏线"));ui.small(crate::localize::tr(ui.ctx(),"当前为单构件TechDraw真实图线；跨构件遮挡仍未核验。"));if crate::icons::action_button(ui,SwIcon::ProjectedView,"恢复原生投影",true,false).clicked(){d.sheet.techdraw=None;d.message="明确恢复原生核验轮廓；外部关联标注须复核".into();}}else{ui.small(crate::localize::tr(ui.ctx(),"当前为核验轮廓；不提供通用隐藏线或构件间遮挡求解"));}
                ui.label(crate::localize::tr(ui.ctx(),"辅助投影"));
                let visible_model=!d.list(&self.doc,&self.hidden_ids,self.rollback_limit).is_empty();
                ui.horizontal_wrapped(|ui| {
                    for v in [View::Left, View::Back, View::Bottom, View::Blank] {
                        if ui.add_enabled(visible_model||v==View::Blank,egui::SelectableLabel::new(d.sheet.extra==v,crate::localize::tr(ui.ctx(),v.label()))).clicked(){d.sheet.extra=v;}
                    }
                });
                if !visible_model{ui.small(crate::localize::tr(ui.ctx(),"无可见模型"));}
            }
            1 => {
                let visible_model=!d.list(&self.doc,&self.hidden_ids,self.rollback_limit).is_empty();
                let has_top=d.sheet.views_inserted&&visible_model;
                ui.horizontal(|ui|{if crate::icons::action_button(ui,SwIcon::TechDrawKernel,"三基面真实剖切",visible_model,false).clicked(){true_section=true;}ui.label(crate::localize::tr(ui.ctx(),"三基面 / 倾角"));});
                ui.separator();
                ui.strong(crate::localize::tr(ui.ctx(),"水平剖视 A-A"));
                ui.small(crate::localize::tr(ui.ctx(),"世界Z高度，层区间为下含上不含；修改来源后须重新生成"));
                ui.horizontal(|ui| {
                    ui.label("Z / mm");
                    ui.add(egui::DragValue::new(&mut d.sheet.level).speed(5.));
                });
                ui.horizontal_wrapped(|ui| {
                    if crate::icons::action_button(ui,crate::icons::SwIcon::SectionCut,"按高度生成",visible_model,false).clicked() {
                        d.sheet.extra = View::Section;
                        d.sheet.section_basis=Some(SectionBasis{model_revision:self.doc.revision,world_z_mm:d.sheet.level,sources:source_basis(&d.list(&self.doc,&self.hidden_ids,self.rollback_limit))});
                        d.sheet.local = false;
                        d.set_tool(Tool::Select);
                    }
                    if crate::icons::action_button(ui,crate::icons::SwIcon::RefPlane,"主视图取高度",has_top,false).clicked() {
                        d.set_tool(Tool::Section);
                    }
                    if crate::icons::action_button(ui,crate::icons::SwIcon::DetailCircleView,"局部剖面",has_top,false).clicked() {
                        d.set_tool(Tool::Local);
                    }
                });
                ui.separator();
                ui.strong(crate::localize::tr(ui.ctx(),"竖向剖视 A-A"));
                ui.small(crate::localize::tr(ui.ctx(),"固定世界X或Y；下含上不含，真实净截面；来源改变须重新生成。"));
                let mut coordinate=d.sheet.vertical_level.unwrap_or(0.);
                ui.horizontal(|ui|{ui.label(crate::localize::tr(ui.ctx(),"剖切坐标 mm"));if ui.add(egui::DragValue::new(&mut coordinate).speed(5.)).changed(){d.sheet.vertical_level=Some(coordinate);}});
                ui.horizontal_wrapped(|ui|{
                    for (view,label,icon) in [(View::SectionX,"固定X生成YZ剖面",crate::icons::SwIcon::SectionCut),(View::SectionY,"固定Y生成XZ剖面",crate::icons::SwIcon::RefPlane)]{
                        if crate::icons::action_button(ui,icon,label,visible_model&&coordinate.is_finite(),d.sheet.extra==view).clicked(){
                            d.sheet.vertical_level=Some(coordinate);d.sheet.extra=view;d.sheet.local=false;
                            d.sheet.vertical_basis=Some(VerticalSectionBasis{view,model_revision:self.doc.revision,world_coordinate_mm:coordinate,sources:source_basis(&d.list(&self.doc,&self.hidden_ids,self.rollback_limit))});
                            d.set_tool(Tool::Select);
                        }
                    }
                });
                ui.small(crate::localize::tr(ui.ctx(),"竖向层体/洞口轮廓可出图；仅实心箱体支持关联尺寸，其他截面可用手工尺寸。"));
                ui.separator();
                ui.strong(crate::localize::tr(ui.ctx(),"局部放大 B"));
                ui.add(egui::Slider::new(&mut d.sheet.magnify, 1.25..=12.).text(crate::localize::tr(ui.ctx(),"放大倍数")));
                if crate::icons::action_button(ui,crate::icons::SwIcon::ZoomIn,"点选放大中心",has_top,false).clicked() {
                    d.set_tool(Tool::Detail);
                }
                if !has_top{ui.small(crate::localize::tr(ui.ctx(),"取点剖面/局部放大须先插入标准三视图。"));}
                ui.small(crate::localize::tr(ui.ctx(),"局部图与剖面共用第四个视图位置，切换后原视图标注会暂时隐藏。"));
                if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"移除辅助视图",true,false).clicked() {
                    d.sheet.extra = View::Blank;
                    d.set_tool(Tool::Select);
                }
            }
            2 => {
                ui.strong(crate::localize::tr(ui.ctx(),"放置标注"));
                if ui.checkbox(&mut d.manual_dimensions,crate::localize::tr(ui.ctx(),"手工尺寸（不关联模型）")).changed(){d.set_tool(Tool::Dim);}
                ui.small(crate::localize::tr(ui.ctx(),"关联尺寸默认吸附真实可见轮廓顶点；手工尺寸不会跟随模型。"));
                let dimension_scene=d.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in ["对齐", "水平", "竖直"].iter().enumerate() {
                        if ui.selectable_value(&mut d.axis, i, crate::localize::tr(ui.ctx(),name)).clicked() {
                            d.set_tool(Tool::Dim);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut d.note)
                            .char_limit(60)
                            .desired_width(158.),
                    );
                    if crate::icons::action_button(ui,crate::icons::SwIcon::NoteAnnotation,"注释",true,false).clicked() {d.set_tool(Tool::Note);}
                    if crate::icons::action_button(ui,crate::icons::SwIcon::LinkedLeader,"关联引线",true,false).clicked(){d.set_tool(Tool::LeaderNote);}
                });
                ui.horizontal(|ui| {
                    ui.label(crate::localize::tr(ui.ctx(),"基准代号"));
                    ui.add(
                        egui::TextEdit::singleline(&mut d.datum)
                            .char_limit(3)
                            .desired_width(55.),
                    );
                    if crate::icons::action_button(ui,crate::icons::SwIcon::DatumFeature,"基准",true,false).clicked() {
                        d.set_tool(Tool::Datum);
                    }
                });
                ui.horizontal(|ui| {
                    let kinds = ["平面度", "垂直度", "平行度", "位置度", "圆度"];
                    egui::ComboBox::from_id_salt("gdt")
                        .selected_text(crate::localize::tr(ui.ctx(),kinds[d.kind]))
                        .width(76.)
                        .show_ui(ui, |ui| {
                            for (i, t) in kinds.iter().enumerate() {
                                ui.selectable_value(&mut d.kind, i, crate::localize::tr(ui.ctx(),t));
                            }
                        });
                    ui.add(
                        egui::DragValue::new(&mut d.tolerance)
                            .speed(0.01)
                            .range(0.001..=100.)
                            .suffix(" mm"),
                    );
                    if crate::icons::action_button(ui,crate::icons::SwIcon::GdtTolerance,"公差",true,false).clicked() {
                        d.set_tool(Tool::Tolerance);
                    }
                });
                ui.checkbox(&mut d.sheet.auto, crate::localize::tr(ui.ctx(),"按明细表页自动编号"));
                ui.horizontal(|ui| {
                    if crate::icons::action_button(ui,crate::icons::SwIcon::BalloonCallout,"手动序号",true,false).clicked() {
                        d.set_tool(Tool::Balloon);
                    }
                    if crate::icons::action_button(ui,crate::icons::SwIcon::CenterlineMark,"中心线",true,false).clicked() {
                        d.set_tool(Tool::Center);
                    }
                });
                ui.separator();
                ui.label(crate::localize::tr_message(ui.ctx(),format!("已放置 {} 条", d.sheet.marks.len())));
                let mut picked_mark=None;
                for (i, m) in d.sheet.marks.iter().enumerate() {
                    let name = match m.kind {
                        Tool::Dim => "尺寸",
                        Tool::LeaderNote => "关联引线",
                        Tool::Center => "中心线",
                        Tool::Balloon => "序号",
                        Tool::Tolerance => "公差",
                        Tool::Datum => "基准",
                        _ => "注释",
                    };
                    if ui
                        .selectable_label(
                            d.selected == Some(i),
                            format!("{}  {}  {}",i+1,crate::localize::tr(ui.ctx(),name),if m.kind==Tool::Dim{
                                if dimension_scene.stale_mark(m){"待复核".into()}else if m.anchors.iter().all(|a|a.binding.is_some()){"关联".into()}else if m.anchors.iter().all(|a|a.entity.is_none()){"手工".into()}else{"旧式近似".into()}
                            }else if m.kind==Tool::LeaderNote{format!("{} · {}", crate::localize::tr(ui.ctx(),if dimension_scene.stale_mark(m){"待复核"}else{"关联"}),short(&m.text,21))}else{short(&m.text,21)}),
                        )
                        .clicked()
                    {
                        picked_mark=Some(i);
                    }
                }
                if let Some(i)=picked_mark{d.set_tool(Tool::Select);d.selected=Some(i);}
                if let Some(i) = d.selected.filter(|i| *i < d.sheet.marks.len()) {
                    let m=d.sheet.marks[i].clone();
                    if matches!(m.kind,Tool::Note|Tool::Datum|Tool::Tolerance){ui.add(egui::TextEdit::singleline(&mut d.sheet.marks[i].text).char_limit(60));}
                    if m.kind==Tool::Dim {
                        for (k,a) in m.anchors.iter().enumerate(){if let Some(b)=&a.binding{
                            let name=a.entity.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).map_or("缺失构件",|e|e.name.as_str());
                            ui.small(crate::localize::tr_message(ui.ctx(),format!("锚点{} · {} · 来源R{}",k+1,short(name,24),b.revision())));
                        }}
                        if dimension_scene.stale_mark(&m){
                            ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"来源几何/剖切位置已变，须明确复核"));
                            if let Some(old)=Scene::stored_distance(&m){ui.label(crate::localize::tr_message(ui.ctx(),format!("原已确认尺寸 {old:.2} mm")));}
                            if let Some(current)=dimension_scene.exact_distance(&m){ui.label(crate::localize::tr_message(ui.ctx(),format!("当前候选尺寸 {current:.2} mm")));}
                            if crate::icons::action_button(ui,SwIcon::ProbeSensor,"预览尺寸复核",true,false).clicked(){review_action=Some((i,false));}
                            if let Some((old,new))=d.dimension_review_values(){
                                ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),format!("确认候选：{old:.2} → {new:.2} mm")));
                                if crate::icons::action_button(ui,SwIcon::CheckOk,"确认复核尺寸",true,false).clicked(){review_action=Some((i,true));}
                            }
                        }
                        if crate::icons::action_button(ui,crate::icons::SwIcon::SmartDimension,"重新取点 · 保留原尺寸直到确认",true,false).clicked(){
                            d.axis=m.axis;d.manual_dimensions=false;d.set_tool(Tool::Dim);d.replace_dimension=Some(i);d.replace_original=Some(m.clone());
                            d.message="依次选取两个真实顶点及尺寸线位置；取消不改变原尺寸".into();
                        }
                    }
                    if m.kind==Tool::LeaderNote {
                        if let Some(a)=m.anchors.first(){if let Some(b)=&a.binding{ui.small(crate::localize::tr_message(ui.ctx(),format!("锚点{} · {} · 来源R{}",1,a.entity.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).map_or("缺失构件",|e|e.name.as_str()),b.revision())));}}
                        if dimension_scene.stale_mark(&m){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"引线来源待复核；原冻结图不变"));}
                        if crate::icons::action_button(ui,SwIcon::LinkedLeader,"重新取点关联引线",true,false).clicked(){d.note=m.text.clone();d.set_tool(Tool::LeaderNote);d.replace_dimension=Some(i);d.replace_original=Some(m.clone());}
                    }
                    let movable = m.kind != Tool::Center&&!(m.kind==Tool::LeaderNote&&dimension_scene.stale_mark(&m));
                    for (n,anchor) in m.anchors.iter().enumerate(){
                        let Some(id)=anchor.entity else{continue};
                        if self.doc.entities.iter().any(|e|e.id==id){continue}
                        ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),format!("锚点 {} 的原构件已删除",n+1)));
                        if let Some(e)=self.doc.entities.iter().find(|e|Some(e.id)==self.selected_id){
                            if crate::icons::action_button_target(ui,SwIcon::Chain,"改关联至",&e.name,&crate::localize::tr_message(ui.ctx(),format!("改关联至 {}",e.name)),true,false).clicked(){repair=Some((i,id,e.id));}
                        }else{ui.label(crate::localize::tr(ui.ctx(),"请先在构件树选中替代构件"));}
                    }
                    ui.horizontal(|ui| {
                        if crate::icons::action_button(ui,crate::icons::SwIcon::Move,"移动",movable,false).clicked() {
                            d.set_tool(Tool::Move);
                        }
                        if crate::icons::action_button(ui,crate::icons::SwIcon::Trash,"删除",true,false).clicked() {
                            d.sheet.marks.remove(i);
                            d.set_tool(Tool::Select);
                        }
                    });
                }
            }
            3 => {
                ui.strong(crate::localize::tr(ui.ctx(),"图纸右栏"));
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in ["明细 BOM", "算量 QTO", "修订", "隐藏"].iter().enumerate()
                    {
                        if ui.selectable_value(&mut d.sheet.table, i, crate::localize::tr(ui.ctx(),name)).clicked() {
                            d.sheet.page = 0;
                        }
                    }
                });
                if d.sheet.table == 2 {
                    ui.text_edit_singleline(&mut d.revision);
                    if crate::icons::action_button(ui,crate::icons::SwIcon::NoteAnnotation,"添加修订记录",true,false).clicked() && !d.revision.trim().is_empty() {
                        d.sheet.changes.push(format!(
                            "R{}  {}",
                            self.doc.revision,
                            d.revision.trim()
                        ));
                        d.revision.clear();
                        d.sheet.page = (d.sheet.changes.len() - 1) / d.sheet.table_rows();
                    }
                } else {
                    ui.small(crate::localize::tr(ui.ctx(),"明细表每行对应一个可见构件。算量表列出几何净体积，含未赋码草稿。"));
                }
                let n = if d.sheet.table == 2 {
                    d.sheet.changes.len()
                } else {
                    d.list(&self.doc, &self.hidden_ids, self.rollback_limit)
                        .len()
                };
                let pages = n.div_ceil(d.sheet.table_rows()).max(1);
                d.sheet.page = d.sheet.page.min(pages - 1);
                ui.horizontal(|ui| {
                    if crate::icons::action_button(ui,crate::icons::SwIcon::Previous,"上一页",d.sheet.page > 0,false)
                        .clicked()
                    {
                        d.sheet.page -= 1;
                    }
                    ui.label(format!("{} / {}", d.sheet.page + 1, pages));
                    if crate::icons::action_button(ui,crate::icons::SwIcon::Skip,"下一页",d.sheet.page + 1 < pages,false)
                        .clicked()
                    {
                        d.sheet.page += 1;
                    }
                });
            }
            4 => { issue_action=d.issue_palette(ui,&current_issue_source); }
            _ => {
                ui.strong(crate::localize::tr(ui.ctx(),"独立图纸册"));
                ui.small(crate::localize::tr(ui.ctx(),"切换已提交图纸；每张独立视图/标注/冻结记录。撤销仅限当前会话图纸。"));
                if let Some(e)=&d.issue_error{ui.colored_label(SW_ERR,e);}
                ui.label(format!("{}/{}",d.sheet_archive.len()+1,MAX_BOOK_SHEETS));
                let active=d.issue_book.id();
                for (sheet,book) in d.book_refs(){let id=book.id();
                    if ui.selectable_label(id==active,Drawing::book_label(sheet,id)).clicked()&&id!=active{book_switch=Some(id);}
                    ui.small(format!("D{} · I{}",book.revision,book.records.len()));
                }
                if crate::icons::action_button(ui,SwIcon::NewDoc,"确认新建空白图框",d.issue_error.is_none()&&d.sheet_archive.len()+1<MAX_BOOK_SHEETS,false).clicked(){book_new=true;}
                if crate::icons::action_button(ui,SwIcon::Trash,"移除空白图纸",d.issue_error.is_none()&&d.empty_unissued()&&!d.sheet_archive.is_empty(),false).clicked(){d.delete_blank_candidate=Some(active);}
                if d.delete_blank_candidate==Some(active){
                    ui.small(crate::localize::tr(ui.ctx(),"仅移除未编辑、未冻结的空白图纸；原有图纸保留。"));
                    if crate::icons::action_button(ui,SwIcon::CheckOk,"确认移除空白图纸",d.empty_unissued()&&!d.sheet_archive.is_empty(),false).clicked(){book_drop=true;}
                    if crate::icons::action_button(ui,SwIcon::ClearX,"取消移除图纸",true,false).clicked(){d.delete_blank_candidate=None;}
                }
            }
        }
        if old.scope != d.sheet.scope {
            d.sheet.page = 0;
            d.reset_camera();
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            inspect=crate::icons::action_button(ui,SwIcon::RuleBolt,"出图检查",true,false).clicked();
            if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出 DXF",true,false).clicked() {
                export = Some(false)
            }
            if crate::icons::action_button(ui,SwIcon::Print,"打印用 SVG",true,false).clicked() {
                export = Some(true)
            }
            if crate::icons::action_button(ui,SwIcon::SaveDisk,"保存工程包",true,false).clicked() {
                save = true;
            }
        });
        d.save_change(old, &mut self.doc);
        if true_section{self.begin_true_section();return;}
        if book_new{self.new_blank_sheet();return;}
        if book_drop{
            if let Some(id)=self.drawing.sheet_archive.first().map(ArchivedSheet::id){let r=self.drawing.switch_sheet(id,&mut self.doc,true);if let Err(e)=r{self.notify(e,true);}}
            return;
        }
        if let Some(id)=book_switch{if let Err(e)=self.drawing.switch_sheet(id,&mut self.doc,false){self.notify(e,true);}return;}
        if let Some(action)=issue_action{self.run_issue_action(action);}
        if let Some((i,old,new))=repair{
            match self.relink_mark(i,old,new){
                Ok(())=>self.notify("标注关联已更新，请核对尺寸。可用撤销恢复",false),
                Err(e)=>self.notify(e,true),
            }
        }
        if let Some((i,confirm))=review_action{
            let scene=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
            let result=if confirm{self.drawing.confirm_dimension_review(&scene,&mut self.doc)}else{self.drawing.prepare_dimension_review(&scene,i)};
            match result{Ok(())=>self.notify(if confirm{"关联尺寸已明确复核并更新"}else{"已预览复核，请确认候选尺寸"},false),Err(e)=>self.notify(e,true)}
        }
        if inspect{self.inspect_sheet();}
        if save {
            self.export_format("ecp");
        }
        if let Some(svg) = export {
            self.export_sheet(svg);
        }
    }
    fn drawing_pending_panel(&mut self,ui:&mut Ui){
        ui.strong(crate::localize::tr(ui.ctx(),"图纸候选待处理"));
        ui.small(crate::localize::tr(ui.ctx(),"完成当前操作或明确取消；切换工具/模块不会清除候选。"));
        if self.drawing.techdraw_draft.is_some(){self.techdraw_panel(ui);return;}
        if self.drawing.paper_draft.is_some(){self.paper_change_panel(ui);return;}
        if self.drawing.layout_draft.is_some(){self.view_layout_panel(ui);return;}
        if self.drawing.issue_preview.is_some(){
            let source=self.drawing.issue_source(&self.doc,&self.hidden_ids,self.rollback_limit);
            if let Some(action)=self.drawing.issue_palette(ui,&source){self.run_issue_action(action);}
            return;
        }
        if let Some((old,new))=self.drawing.dimension_review_values(){
            ui.colored_label(SW_BLUE,crate::localize::tr_message(ui.ctx(),format!("确认候选：{old:.2} → {new:.2} mm")));
            let scene=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
            if !self.drawing.dimension_review_current(&scene){ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"尺寸候选已过期；原尺寸和候选保留"));}
            if crate::icons::action_button(ui,SwIcon::CheckOk,"确认复核尺寸",true,false).clicked(){
                let result=self.drawing.confirm_dimension_review(&scene,&mut self.doc);
                if let Err(e)=result{self.drawing.message=e.into();self.notify(e,true);}
            }
        }else{
            ui.label(crate::localize::tr_message(ui.ctx(),format!("已选择 {} 个锚点",self.drawing.anchors.len())));
            ui.small(crate::localize::tr(ui.ctx(),"在图面继续取点或放置标注。"));
        }
        if self.drawing.has_pending_edit()&&crate::icons::action_button(ui,SwIcon::ClearX,"取消当前图纸候选",true,false).clicked(){self.drawing.cancel_tool();self.notify("已取消图纸候选；原图纸和历史不变",false);}
        if !self.drawing.message.is_empty(){ui.small(crate::localize::tr_message(ui.ctx(),&self.drawing.message));}
    }
    pub(super) fn drawing_canvas(&mut self, ui: &mut Ui) {
        self.drawing.canvas(
            ui,
            &mut self.doc,
            &self.hidden_ids,
            self.rollback_limit,
            &mut self.selected_id,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(app: &EngCraftDesktopApp) -> Scene {
        app.drawing
            .scene(&app.doc, &app.hidden_ids, app.rollback_limit)
    }
    fn app() -> EngCraftDesktopApp {
        let mut a = EngCraftDesktopApp::initial();
        // These interaction tests require actual rectangular source geometry,
        // never the seed's unsupported site/MEP envelopes.
        a.doc.entities[0].category=EntityCategory::BimSlab;
        a.doc.entities[0].name="Synthetic rectangular drawing fixture".into();
        a.doc.entities.retain(|e|PaperModel::prepare(e).is_ok());
        a.recompute_all();
        a.switch_module(ModuleId::Drawing2D);
        assert!(a.insert_standard_views());
        a.drawing.sheet.number="GA-001".into();
        a.drawing.sheet.title="总装布置图".into();
        a.drawing.sheet.table=0;
        a.drawing.sync(&mut a.doc);
        a
    }
    fn r11_wall()->EngCraftDesktopApp{
        let mut a=EngCraftDesktopApp::blank();let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::from_u128(11);e.name="Native wall through opening".into();e.category=EntityCategory::BimWall;e.origin=FixedPoint3D::from_mm(1000,2000,0);e.dims=ExactDimension3D::from_mm(4000,300,3000);e.cylinder=None;e.property_overrides.clear();e.openings=vec![eng_core::ExactOpening{id:"opening-1".into(),label:"Opening".into(),orientation:Some(eng_core::OpeningOrientation::WallXzThroughY),width:FixedLength::from_mm(1000),height:FixedLength::from_mm(2000),offset_x:FixedLength::from_mm(500),sill_height:FixedLength::from_mm(500)}];a.doc.entities=vec![e];a.recompute_all();a.switch_module(ModuleId::Drawing2D);a
    }
    #[test]
    fn r11_actual_paper_button_cannot_draw_material_edge_across_wall_void(){
        let mut a=r11_wall();let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::full_click;
        full_click(&mut a,&ctx,"标准三视图");full_click(&mut a,&ctx,"剖面 / 局部");a.drawing.sheet.level=1500.;full_click(&mut a,&ctx,"按高度生成");
        let s=scene(&a);let f=s.frame(View::Section).unwrap();let hit=s.hits.iter().find(|h|h.view==View::Section).unwrap();
        let crossing=hit.lines.iter().any(|line|{let [p,q]=line.map(|p|f.model(p));(p.y-q.y).abs()<0.05&&p.x.min(q.x)<1499.&&p.x.max(q.x)>2501.});
        assert!(!crossing,"actual paper section drew material edge across the entire through void");
    }
    #[test]
    fn r11_actual_paper_reference_not_formal(){
        let mut a=r11_wall();a.doc.entities[0].assembly_group="2D-DXF-Reconstructed".into();let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::full_click;
        full_click(&mut a,&ctx,"标准三视图");a.drawing.sheet.number="REF-1".into();
        let dir=std::env::temp_dir().join(format!("engos-r11-ref-{}",Uuid::new_v4()));a.export_dir=dir.clone();full_click(&mut a,&ctx,"导出DXF");
        assert!(!dir.join("drawing_A3.dxf").exists(),"reference envelope wrongly exported as paper entity");
    }
    fn r11_generate(a:&mut EngCraftDesktopApp,ctx:&egui::Context,z:f32){
        use crate::compact_ui_tests::full_click;
        if !a.drawing.sheet.views_inserted{full_click(a,ctx,"标准三视图");}
        full_click(a,ctx,"剖面 / 局部");a.drawing.sheet.level=z;full_click(a,ctx,"按高度生成");
        assert!(!scene(a).section_stale);
    }
    fn r11_output(a:&mut EngCraftDesktopApp,ctx:&egui::Context,label:&str){
        use crate::compact_ui_tests::full_click;full_click(a,ctx,"文件");full_click(a,ctx,"导出");full_click(a,ctx,label);
    }
    #[test]
    fn r11_actual_paper_wall_frozen_source_and_export_roundtrip(){
        let mut a=r11_wall();let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::{full_click,capture_context};
        assert!(a.drawing.is_blank_sheet());capture_context(&mut a,&ctx,"R11_zh_blank");
        r11_generate(&mut a,&ctx,1500.);
        a.drawing.sheet.number="R11-WALL-01".into();a.drawing.sheet.title="Synthetic wall section".into();a.drawing.sheet.author="QA".into();a.drawing.sync(&mut a.doc);
        let s=scene(&a);let f=s.frame(View::Section).unwrap();let ev=s.evidence.iter().find(|e|e.view=="Section").unwrap();
        assert_eq!(ev.uncropped_section_area_mm2,Some(900000.));assert_eq!(ev.world_z_mm,Some(1500.));assert_eq!(ev.source_uuid,a.doc.entities[0].id);assert_eq!(ev.source_sha256,eng_bundle::model_geometry_sha256(&a.doc.entities[0]));assert_eq!(ev.model_revision,a.doc.revision);
        assert!(s.items.iter().any(|i|i.layer==HATCH));for i in &s.items{if i.layer==HATCH{if let Ink::Line(p,q)=i.ink{let m=f.model(p.lerp(q,0.5));assert!(!(m.x>1500.05&&m.x<2499.95&&m.y< -2000.05&&m.y> -2299.95),"hatch falsely crosses void");}}}
        let front=s.frame(View::Front).unwrap();let h=s.hits.iter().find(|h|h.view==View::Front).unwrap();assert!(h.lines.iter().any(|l|{let [p,q]=l.map(|p|front.model(p));(p.x-1500.).abs()<0.1&&(q.x-1500.).abs()<0.1&&(p.y-q.y).abs()>1999.}));
        capture_context(&mut a,&ctx,"R11_zh_wall_section");a.ui_lang=UiLang::EnUs;capture_context(&mut a,&ctx,"R11_en_wall_section");a.ui_lang=UiLang::ZhCn;
        let dir=std::env::temp_dir().join(format!("engos-r11-wall-{}",Uuid::new_v4()));a.export_dir=dir.clone();
        r11_output(&mut a,&ctx,"工程图 A3 SVG");r11_output(&mut a,&ctx,"工程图 DXF");
        let svg=std::fs::read(dir.join("drawing_A3.svg")).unwrap();let dxf=std::fs::read(dir.join("drawing_A3.dxf")).unwrap();
        if let Some(output)=std::env::var_os("ENGOS_PAPER_TEST_OUTPUT"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();std::fs::write(d.join("R11_wall.svg"),&svg).unwrap();std::fs::write(d.join("R11_wall.dxf"),&dxf).unwrap();}
        full_click(&mut a,&ctx,"发图记录");a.drawing.issue_purpose="Synthetic boundary review".into();full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_some());full_click(&mut a,&ctx,"确认冻结快照");assert_eq!(a.drawing.issue_book.records.len(),1);let frozen=serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap();
        // Direct source change without revision must still invalidate section binding.
        let rev=a.doc.revision;a.doc.entities[0].openings[0].width=FixedLength::from_mm(500);
        assert_eq!(a.doc.revision,rev);assert!(scene(&a).section_stale);assert!(!a.drawing_geometry_ready());
        capture_context(&mut a,&ctx,"R11_zh_section_stale");full_click(&mut a,&ctx,"完成并继续  ›");assert_ne!(a.doc.workflow.steps[2],eng_bundle::StepStatus::Done);
        r11_output(&mut a,&ctx,"工程图 DXF");assert_eq!(std::fs::read(dir.join("drawing_A3.dxf")).unwrap(),dxf);a.manager.report=None;
        r11_generate(&mut a,&ctx,1500.);assert_eq!(scene(&a).evidence.iter().find(|e|e.view=="Section").unwrap().uncropped_section_area_mm2,Some(1050000.));
        assert_eq!(serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap(),frozen);
        capture_context(&mut a,&ctx,"R11_zh_wall_regenerated");
        let bytes=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
        assert!(!scene(&a).section_stale);assert_eq!(serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap(),frozen);
        let mut d=unpack_ecp_bundle(&bytes).unwrap().1;d.drawing.as_object_mut().unwrap().remove("section_basis");a.replace_document(d);
        assert!(scene(&a).section_stale);assert_eq!(serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap(),frozen);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn r17p_actual_vertical_wall_sections_frozen_exports_and_stale(){
        let mut a=r11_wall();let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::{full_click,capture_context};
        assert!(a.drawing.is_blank_sheet());full_click(&mut a,&ctx,"标准三视图");full_click(&mut a,&ctx,"剖面 / 局部");
        a.drawing.sheet.vertical_level=Some(2150.);full_click(&mut a,&ctx,"固定Y生成XZ剖面");let s=scene(&a);assert!(!s.section_stale);assert!(a.drawing_geometry_ready());
        let f=s.frame(View::SectionY).unwrap();let e=s.evidence.iter().find(|e|e.view=="SectionY").unwrap();assert_eq!(e.uncropped_section_area_mm2,Some(10_000_000.));assert_eq!(e.world_y_mm,Some(2150.));assert!(e.world_x_mm.is_none()&&e.world_z_mm.is_none());assert_eq!(e.source_uuid,a.doc.entities[0].id);assert_eq!(e.source_sha256,eng_bundle::model_geometry_sha256(&a.doc.entities[0]));
        let h=s.hits.iter().find(|h|h.view==View::SectionY).unwrap();assert!(h.lines.iter().any(|l|{let [p,q]=l.map(|p|f.model(p));(p.x-1500.).abs()<0.1&&(q.x-1500.).abs()<0.1&&(p.y-q.y).abs()>1999.}));
        for item in &s.items{if item.layer==HATCH{if let Ink::Line(p,q)=item.ink{if f.window.contains(p)&&f.window.contains(q){let m=f.model(p.lerp(q,0.5));assert!(!(m.x>1500.05&&m.x<2499.95&&m.y< -500.05&&m.y> -2499.95));}}}}
        a.drawing.sheet.number="R17P-XZ-01".into();a.drawing.sheet.title="Synthetic vertical wall section".into();a.drawing.sheet.author="QA".into();a.drawing.sync(&mut a.doc);
        capture_context(&mut a,&ctx,"R17P_zh_wall_xz");a.ui_lang=UiLang::EnUs;capture_context(&mut a,&ctx,"R17P_en_wall_xz");a.ui_lang=UiLang::ZhCn;
        let dir=std::env::temp_dir().join(format!("engos-r17p-wall-{}",Uuid::new_v4()));a.export_dir=dir.clone();r11_output(&mut a,&ctx,"工程图 A3 SVG");r11_output(&mut a,&ctx,"工程图 DXF");let svg=std::fs::read(dir.join("drawing_A3.svg")).unwrap();let dxf=std::fs::read(dir.join("drawing_A3.dxf")).unwrap();assert!(String::from_utf8_lossy(&svg).contains("XZ SECTION A-A"));
        full_click(&mut a,&ctx,"发图记录");a.drawing.issue_purpose="Synthetic vertical cut review".into();full_click(&mut a,&ctx,"预览发图快照");assert!(a.drawing.issue_preview.is_some());full_click(&mut a,&ctx,"确认冻结快照");let frozen=serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap();
        full_click(&mut a,&ctx,"剖面 / 局部");a.drawing.sheet.vertical_level=Some(2000.);full_click(&mut a,&ctx,"固定X生成YZ剖面");let s=scene(&a);assert!(!s.section_stale);let e=s.evidence.iter().find(|e|e.view=="SectionX").unwrap();assert_eq!(e.uncropped_section_area_mm2,Some(300000.));assert_eq!(e.world_x_mm,Some(2000.));assert_eq!(serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap(),frozen);capture_context(&mut a,&ctx,"R17P_zh_wall_yz");
        let f=s.frame(View::SectionX).unwrap();for i in &s.items{if i.layer==HATCH{if let Ink::Line(p,q)=i.ink{if f.window.contains(p)&&f.window.contains(q){let m=f.model(p.lerp(q,0.5));assert!(!(m.x>2000.05&&m.x<2299.95&&m.y< -500.05&&m.y> -2499.95));}}}}
        let svg_yz=s.svg();let dxf_yz=s.dxf();let ecp=pack_ecp_bundle(&a.export_snapshot()).unwrap();a.replace_document(unpack_ecp_bundle(&ecp).unwrap().1);assert!(!scene(&a).section_stale);assert_eq!(scene(&a).evidence.iter().find(|e|e.view=="SectionX").unwrap().uncropped_section_area_mm2,Some(300000.));assert_eq!(serde_json::to_value(&a.drawing.issue_book.records[0]).unwrap(),frozen);
        a.doc.entities[0].openings[0].height=FixedLength::from_mm(1000);assert!(scene(&a).section_stale);assert!(!a.drawing_geometry_ready());capture_context(&mut a,&ctx,"R17P_zh_stale");r11_output(&mut a,&ctx,"工程图 DXF");assert_eq!(std::fs::read(dir.join("drawing_A3.dxf")).unwrap(),dxf);a.manager.report=None;
        full_click(&mut a,&ctx,"剖面 / 局部");a.drawing.sheet.vertical_level=Some(6000.);full_click(&mut a,&ctx,"固定X生成YZ剖面");assert!(!scene(&a).section_stale);assert!(!a.drawing_geometry_ready());assert!(!scene(&a).evidence.iter().any(|e|e.view=="SectionX"));r11_output(&mut a,&ctx,"工程图 DXF");assert_eq!(std::fs::read(dir.join("drawing_A3.dxf")).unwrap(),dxf);
        if let Some(output)=std::env::var_os("ENGOS_PAPER_TEST_OUTPUT"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();for (n,bytes) in [("R17P_wall_xz.svg",svg),("R17P_wall_xz.dxf",dxf),("R17P_wall_yz.svg",svg_yz.into_bytes()),("R17P_wall_yz.dxf",dxf_yz.into_bytes()),("R17P_wall_yz.ecp",ecp)]{std::fs::write(d.join(n),bytes).unwrap();}}
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn r17p_layered_blind_void_and_half_open_cut_edges(){
        let mut a=r11_wall();let mut e=a.doc.entities[0].clone();e.id=Uuid::from_u128(12);e.name="Layered blind void".into();e.category=EntityCategory::SketchExtrusion;e.origin=FixedPoint3D::from_mm(-2000,1000,2000);e.dims=ExactDimension3D::from_mm(1000,600,200);e.openings.clear();
        e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[]}]},{"lo":100,"hi":200,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[[{"x":100,"y":100},{"x":100,"y":300},{"x":300,"y":300},{"x":300,"y":100},{"x":100,"y":100}]]}]}]"#.into());
        for(k,v)in [("cad.volume_m3","0.116"),("cad.area_m2","0.6"),("cad.surface_m2","1.92")]{e.property_overrides.insert(k.into(),v.into());}
        let model=PaperModel::prepare(&e).unwrap();assert_eq!(model.vertical_trace(View::SectionY,1250.).unwrap().section_area_mm2,Some(180000.));assert_eq!(model.vertical_trace(View::SectionY,1100.).unwrap().section_area_mm2,Some(180000.));assert_eq!(model.vertical_trace(View::SectionY,1300.).unwrap().section_area_mm2,Some(200000.));assert_eq!(model.vertical_trace(View::SectionY,1600.).unwrap().section_area_mm2,None);assert!(model.vertical_trace(View::SectionX,f32::NAN).is_err());
        a.doc.entities=vec![e];a.recompute_all();let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::{full_click,capture_context};full_click(&mut a,&ctx,"标准三视图");full_click(&mut a,&ctx,"剖面 / 局部");a.drawing.sheet.vertical_level=Some(1250.);full_click(&mut a,&ctx,"固定Y生成XZ剖面");let s=scene(&a);assert_eq!(s.evidence.iter().find(|e|e.view=="SectionY").unwrap().uncropped_section_area_mm2,Some(180000.));assert!(s.hits.iter().find(|h|h.view==View::SectionY).unwrap().exact.is_none());capture_context(&mut a,&ctx,"R17P_zh_layered_blind_cut");
    }
    #[test]
    fn r17p_real_solid_vertical_section_linked_vertex_dimension(){
        let mut a=r11_wall();a.doc.entities[0].openings.clear();a.recompute_all();let ctx=egui::Context::default();install_solidworks_theme(&ctx);use crate::compact_ui_tests::full_click;
        full_click(&mut a,&ctx,"标准三视图");full_click(&mut a,&ctx,"剖面 / 局部");a.drawing.sheet.vertical_level=Some(2150.);full_click(&mut a,&ctx,"固定Y生成XZ剖面");
        let s=scene(&a);let f=s.frame(View::SectionY).unwrap();let p=s.exact_anchor(f.paper(pos2(1000.,0.))).unwrap();let q=s.exact_anchor(f.paper(pos2(5000.,0.))).unwrap();assert_eq!(s.exact_point(&p).unwrap()[0],FixedLength::from_mm(1000));assert_eq!(s.exact_point(&q).unwrap()[0],FixedLength::from_mm(5000));
        let m=Mark{kind:Tool::Dim,anchors:vec![p,q],at:[0.,0.],text:String::new(),axis:1};assert_eq!(s.exact_distance(&m),Some(4000.));a.drawing.sheet.vertical_level=Some(2200.);full_click(&mut a,&ctx,"固定Y生成XZ剖面");assert!(scene(&a).stale_mark(&m));
    }
    #[test]
    fn r11_actual_layered_section_slab_hole_and_nonrectangular_outline(){
        let mut a=r11_wall();let mut e=a.doc.entities[0].clone();e.id=Uuid::from_u128(12);e.name="Eccentric hole layers".into();e.category=EntityCategory::SketchExtrusion;e.origin=FixedPoint3D::from_mm(-2000,1000,2000);e.dims=ExactDimension3D::from_mm(1000,600,200);e.openings.clear();
        e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[]}]},{"lo":100,"hi":200,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":600},{"x":0,"y":600},{"x":0,"y":0}],"interiors":[[{"x":100,"y":100},{"x":100,"y":300},{"x":300,"y":300},{"x":300,"y":100},{"x":100,"y":100}]]}]}]"#.into());
        for(k,v)in [("cad.volume_m3","0.116"),("cad.area_m2","0.6"),("cad.surface_m2","1.92")]{e.property_overrides.insert(k.into(),v.into());}
        a.doc.entities=vec![e.clone()];a.recompute_all();let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        r11_generate(&mut a,&ctx,2050.);assert_eq!(scene(&a).evidence.iter().find(|e|e.view=="Section").unwrap().uncropped_section_area_mm2,Some(600000.));
        r11_generate(&mut a,&ctx,2150.);let s=scene(&a);assert_eq!(s.evidence.iter().find(|e|e.view=="Section").unwrap().uncropped_section_area_mm2,Some(560000.));
        let f=s.frame(View::Section).unwrap();for i in &s.items{if i.layer==HATCH{if let Ink::Line(p,q)=i.ink{let m=f.model(p.lerp(q,0.5));assert!(!(m.x> -1899.95&&m.x< -1700.05&&m.y< -1100.05&&m.y> -1299.95));}}}
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R11_zh_layer_section");a.ui_lang=UiLang::EnUs;crate::compact_ui_tests::capture_context(&mut a,&ctx,"R11_en_layer_section");a.ui_lang=UiLang::ZhCn;
        let dir=std::env::temp_dir().join(format!("engos-r11-layers-{}",Uuid::new_v4()));a.export_dir=dir.clone();a.drawing.sheet.number="R11-LAYER".into();
        r11_output(&mut a,&ctx,"工程图 A3 SVG");r11_output(&mut a,&ctx,"工程图 DXF");
        if let Some(output)=std::env::var_os("ENGOS_PAPER_TEST_OUTPUT"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();for ext in ["svg","dxf"]{std::fs::copy(dir.join(format!("drawing_A3.{ext}")),d.join(format!("R11_layers.{ext}"))).unwrap();}}
        let mut l=e.clone();l.id=Uuid::from_u128(13);l.name="L-shaped profile".into();l.property_overrides.clear();
        cad::load_dxf_profile(&mut l,vec![[0.,0.],[1000.,0.],[1000.,300.],[300.,300.],[300.,600.],[0.,600.],[0.,0.]],vec![],200.).unwrap();
        a.doc.entities=vec![l];a.selected_id=None;a.recompute_all();r11_generate(&mut a,&ctx,2150.);
        let s=scene(&a);assert_eq!(s.evidence.iter().find(|e|e.view=="Section").unwrap().uncropped_section_area_mm2,Some(390000.));let f=s.frame(View::Top).unwrap();let hit=s.hits.iter().find(|h|h.view==View::Top).unwrap();assert!(hit.lines.iter().any(|l|{let [p,q]=l.map(|p|f.model(p));(p.x+1700.).abs()<0.1&&(q.x+1700.).abs()<0.1&&(p.y-q.y).abs()>299.}));
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R11_zh_L_outline");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn r11_actual_native_slab_cut_top_hole_scale_and_invalid_direction(){
        let mut a=r11_wall();let e=&mut a.doc.entities[0];e.category=EntityCategory::BimSlab;e.name="Native slab through opening".into();e.origin=FixedPoint3D::from_mm(7000,2000,4000);e.dims=ExactDimension3D::from_mm(4000,3000,250);
        let op=&mut e.openings[0];op.orientation=Some(eng_core::OpeningOrientation::SlabXyThroughZ);op.width=FixedLength::from_mm(1000);op.height=FixedLength::from_mm(500);op.offset_x=FixedLength::from_mm(1000);op.sill_height=FixedLength::from_mm(500);
        a.recompute_all();let ctx=egui::Context::default();install_solidworks_theme(&ctx);r11_generate(&mut a,&ctx,4125.);
        a.drawing.sheet.number="R11-SLAB".into();a.drawing.sheet.scale=50.;
        let s=scene(&a);let ev=s.evidence.iter().find(|e|e.view=="Section").unwrap();assert_eq!(ev.uncropped_section_area_mm2,Some(11500000.));assert_eq!(ev.paper_scale_denominator,50.);
        let f=s.frame(View::Section).unwrap();for i in &s.items{if i.layer==HATCH{if let Ink::Line(p,q)=i.ink{let m=f.model(p.lerp(q,0.5));assert!(!(m.x>8000.05&&m.x<8999.95&&m.y< -2500.05&&m.y> -2999.95));}}}
        let f=s.frame(View::Top).unwrap();let hit=s.hits.iter().find(|h|h.view==View::Top).unwrap();assert!(hit.lines.iter().any(|l|{let [p,q]=l.map(|p|f.model(p));(p.x-8000.).abs()<0.1&&(q.x-8000.).abs()<0.1&&(p.y-q.y).abs()>499.}));
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R11_zh_slab_cut");
        a.drawing.sheet.scale=100.;let s=scene(&a);assert_eq!(s.evidence.iter().find(|e|e.view=="Section").unwrap().paper_scale_denominator,100.);
        let dir=std::env::temp_dir().join(format!("engos-r11-slab-{}",Uuid::new_v4()));a.export_dir=dir.clone();r11_output(&mut a,&ctx,"工程图 A3 SVG");r11_output(&mut a,&ctx,"工程图 DXF");
        if let Some(output)=std::env::var_os("ENGOS_PAPER_TEST_OUTPUT"){let d=PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();for ext in ["svg","dxf"]{std::fs::copy(dir.join(format!("drawing_A3.{ext}")),d.join(format!("R11_slab.{ext}"))).unwrap();}}
        let raw=std::fs::read(dir.join("drawing_A3.dxf")).unwrap();a.doc.entities[0].openings[0].orientation=None;assert!(!a.drawing_geometry_ready());r11_output(&mut a,&ctx,"工程图 DXF");assert_eq!(std::fs::read(dir.join("drawing_A3.dxf")).unwrap(),raw);
        crate::compact_ui_tests::capture_context(&mut a,&ctx,"R11_zh_slab_invalid_direction");std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn view_conventions_and_cut_planes() {
        let mut a = app();
        let v = scene(&a);
        let top = v.frame(View::Top).unwrap();
        let front = v.frame(View::Front).unwrap();
        assert!(top.window.center().y < front.window.center().y);
        assert!(v.frame(View::Right).unwrap().window.center().x > front.window.center().x);
        a.drawing.sheet.first = true;
        let v = scene(&a);
        let top = v.frame(View::Top).unwrap();
        let front = v.frame(View::Front).unwrap();
        assert!(top.window.center().y > front.window.center().y);
        assert!(v.frame(View::Right).unwrap().window.center().x < front.window.center().x);
        a.drawing.set_tool(Tool::Section);
        let q = front.paper(pos2(front.mid.x, -2000.));
        a.drawing.place(&v, q).unwrap();
        let s = scene(&a);
        assert!((a.drawing.sheet.level - 2000.).abs() < 0.01);
        assert!(s.items.iter().any(|i| i.layer == HATCH));
        a.drawing.sheet.level = 1e6;
        assert!(!scene(&a).items.iter().any(|i| i.layer == HATCH));
        a.drawing.set_tool(Tool::Detail);
        a.drawing.place(&v, top.window.center()).unwrap();
        let detail = scene(&a).frame(View::Detail).unwrap();
        assert!((detail.k / top.k - 3.).abs() < 0.001);
        a.drawing.set_tool(Tool::Local);
        a.drawing.place(&v, top.window.center()).unwrap();
        assert!(a.drawing.sheet.local);
        assert!(scene(&a).frame(View::Section).is_some());
    }
    #[test]
    fn annotations_follow_model_and_survive_ecp() {
        let mut a = app();
        let id = a.doc.entities[0].id;
        a.drawing.sheet.scope = Some(id);
        let v = scene(&a);
        let f = v.frame(View::Top).unwrap();
        let bbox = bounds(&a.doc.entities[0], View::Top);
        let p = f.paper(bbox.left_top());
        let end = f.paper(bbox.right_top());
        let label = p + vec2(12., -8.);
        a.drawing.set_tool(Tool::Dim);
        a.drawing.place(&v, p).unwrap();
        assert!(a
            .drawing
            .place(&v, v.frame(View::Front).unwrap().window.center())
            .is_err());
        a.drawing.place(&v, end).unwrap();
        a.drawing.place(&v, label).unwrap();
        let measurement = |s: &Scene| {
            s.items
                .iter()
                .find_map(|i| match &i.ink {
                    Ink::Label(_, _, t) if i.layer == DIM => t.parse::<f32>().ok(),
                    _ => None,
                })
                .unwrap()
        };
        assert!((measurement(&scene(&a)) - bbox.width()).abs() < 0.05);
        for t in [
            Tool::Datum,
            Tool::Tolerance,
            Tool::Balloon,
            Tool::Center,
            Tool::Note,
        ] {
            a.drawing.set_tool(t);
            a.drawing.place(&v, p).unwrap();
            if t != Tool::Center && t != Tool::Note {
                a.drawing.place(&v, label).unwrap();
            }
        }
        assert_eq!(a.drawing.sheet.marks.len(), 6);
        a.doc.entities[0].dims.length = FixedLength::from_mm(13500);
        assert!((measurement(&scene(&a)) - 13500.).abs() < 0.1);
        a.drawing.sync(&mut a.doc);
        let (_, doc) = unpack_ecp_bundle(&pack_ecp_bundle(&a.doc).unwrap()).unwrap();
        let mut other = app();
        other.replace_document(doc);
        assert_eq!(a.drawing.sheet, other.drawing.sheet);
        assert_eq!(scene(&other).missing, 0);
        other.hidden_ids.insert(id);
        assert_eq!(scene(&other).missing, 5);
    }
    #[test]
    fn table_page_and_history() {
        let mut a = app();
        let old = a.drawing.sheet.clone();
        a.drawing.sheet.table = 2;
        a.drawing.sheet.changes = (1..=19).map(|i| format!("Change {i}")).collect();
        a.drawing.sheet.page = 1;
        a.drawing.save_change(old.clone(), &mut a.doc);
        let svg = scene(&a).svg();
        assert!(svg.contains("Change 19"));
        assert!(!svg.contains("Change 17"));
        a.drawing.history(false, &mut a.doc);
        assert_eq!(a.drawing.sheet, old);
        a.drawing.history(true, &mut a.doc);
        assert_eq!(a.drawing.sheet.page, 1);
        a.drawing.sheet.table = 1;
        assert!(scene(&a).svg().contains("QTO"));
    }
    #[test]
    fn every_ribbon_action_at_desktop_width() {
        let mut a = app();
        let dir = std::env::temp_dir().join(format!("drawing-test-{}", Uuid::new_v4()));
        a.export_dir = dir.clone();
        let ctx = egui::Context::default();
        install_solidworks_theme(&ctx);
        let run = |app: &mut EngCraftDesktopApp, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect(0., 0., 1680., 900.)),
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
        click(&mut a, "3D四视图");
        assert_eq!(a.vp.mode, ViewportMode::QuadView3D);
        click(&mut a, "标准三视图");
        assert_eq!(a.vp.mode, ViewportMode::Drawing2D);
        click(&mut a, "投影视图");
        assert!(a.drawing.sheet.first);
        for (name, t) in [
            ("剖面视图", Tool::Section),
            ("局部视图", Tool::Detail),
            ("智能尺寸", Tool::Dim),
            ("注释", Tool::Note),
            ("关联引线", Tool::LeaderNote),
            ("零件序号", Tool::Balloon),
            ("形位公差", Tool::Tolerance),
            ("基准特征", Tool::Datum),
            ("中心线", Tool::Center),
        ] {
            click(&mut a, name);
            assert_eq!(a.drawing.tool, t, "{name}");
        }
        click(&mut a, "表格");
        assert_eq!(a.drawing.group, 3);
        click(&mut a, "视图调色板");
        assert_eq!(a.task_tab, TaskTab::None);
        click(&mut a, "导出DXF");
        assert!(dir.join("drawing_A3.dxf").is_file());
        click(&mut a, "返回3D");
        assert_eq!(a.active_module, ModuleId::Features);
        std::fs::remove_file(dir.join("drawing_A3.dxf")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn export_same_scene() {
        let mut a = app();
        a.drawing.sheet.extra = View::Section;
        a.drawing.sheet.level = 2200.;
        a.drawing.sheet.section_basis=Some(SectionBasis{model_revision:a.doc.revision,world_z_mm:2200.,sources:source_basis(&a.drawing.list(&a.doc,&a.hidden_ids,a.rollback_limit))});
        a.drawing.sheet.auto = true;
        a.drawing.sheet.author = "EngCraft OS".into();
        a.drawing.sheet.title = "模块化工程 · 总装布置图".into();
        let v = scene(&a);
        let front = v.frame(View::Front).unwrap();
        let b = bounds(&a.doc.entities[0], View::Front);
        a.drawing.set_tool(Tool::Dim);
        for q in [
            front.paper(b.left_bottom()),
            front.paper(b.right_bottom()),
            front.window.center_bottom(),
        ] {
            a.drawing.place(&v, q).unwrap();
        }
        let s = scene(&a);
        let d = s.dxf();
        let svg = s.svg();
        assert!(
            d.contains("HATCH")
                && d.contains("A-A")
                && d.contains("BOM")
                && d.contains("DIMENSIONS")
        );
        assert!(d.ends_with("0\nEOF\n"));
        assert_eq!(s.items.len(), svg.lines().count() - 1);
        if let Some(dir) = std::env::var_os("ENGCRAFT_TEST_OUTPUT") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("sheet.svg"), svg).unwrap();
            std::fs::write(dir.join("sheet.dxf"), d).unwrap();
        }
    }
}

impl Drawing {
    pub(super) fn review_sheet(&self, ids: &std::collections::HashSet<Uuid>) -> Vec<String> {
        let mut notes = Vec::new();
        if self.sheet.number.trim().is_empty() {
            notes.push("缺少图号".into())
        }
        if self.sheet.scope.is_some_and(|id| !ids.contains(&id)) {
            notes.push("图纸范围指向已删除构件".into())
        }
        for (i, m) in self.sheet.marks.iter().enumerate() {
            if m.anchors
                .iter()
                .any(|a| a.entity.is_some_and(|id| !ids.contains(&id)))
            {
                notes.push(format!("第 {} 条标注关联的构件已删除", i + 1));
            }
        }
        notes
    }
}
#[test]
fn detect_orphan_sheet_scope() {
    let mut d = Drawing::default();
    let id = Uuid::new_v4();
    d.sheet.scope = Some(id);
    assert!(d
        .review_sheet(&Default::default())
        .iter()
        .any(|s| s.contains("范围")));
    assert!(!d
        .review_sheet(&[id].into_iter().collect())
        .iter()
        .any(|s| s.contains("范围")));
}

impl EngCraftDesktopApp {
    fn check_sheet_scene(&self, scene: &Scene) -> Vec<String> {
        let mut notes=self.check_sheet_scene_for(&self.drawing,scene,&self.hidden_ids,self.rollback_limit);
        if self.drawing.book_mode&&self.drawing.duplicate_numbers(){notes.push("图纸册图号重复，须明确唯一图号".into());}notes
    }
    fn check_sheet_scene_for(&self,drawing:&Drawing,scene:&Scene,hidden:&HashSet<Uuid>,limit:usize)->Vec<String>{
        let ids = self.doc.entities.iter().map(|e| e.id).collect();
        let mut notes = drawing.review_sheet(&ids);
        if let Some(error)=&drawing.issue_error{notes.push(format!("发图档案完整性异常：{error}"));}
        let visible = drawing.list(&self.doc, hidden, limit);
        for e in &visible {
            if let Err(reason) = cad::check_body(e) {
                notes.push(format!("{} · {reason}", e.name));
            }
        }
        if scene.views.is_empty(){
            notes.push("当前只有空白图框，未插入模型视图；请先明确插入三视图或辅助视图".into());
        }else if visible.is_empty()||scene.hits.is_empty(){
            notes.push("图纸未包含可见构件轮廓，请检查图纸范围、隐藏状态和剖切位置".into());
        }
        notes.extend(scene.geometry_issues.iter().cloned());
        if scene.section_stale{notes.push("剖切位置或来源已变化；须重新生成剖面".into());}
        if scene.views.iter().any(|f|f.kind.section())&&!scene.hits.iter().any(|h|h.view.section()){notes.push("当前剖切位置无已核截面，禁止正式出图".into());}
        if scene.cropped { notes.push("投影视图超出图框，请切换自动比例或缩小比例".into()); }
        for i in &scene.stale_leaders{notes.push(format!("第 {} 条关联引线来源变化，须重新取点",i+1));}
        for i in &scene.stale_dimensions{notes.push(format!("第 {} 条关联尺寸来源几何或剖切位置已变化，请复核或重新取点",i+1));}
        for e in &visible{if ["cad.feature_dependency_stale","cad.source_sketch_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true")){notes.push(format!("{} · 来源特征待复核，禁止正式出图",e.name));}}
        if scene.missing > 0 {
            let drawn: HashSet<_> = scene.labels.iter().map(|(_, i)| *i).collect();
            for (i, m) in drawing.sheet.marks.iter().enumerate() {
                if !drawn.contains(&i)
                    && !m
                        .anchors
                        .iter()
                        .any(|a| a.entity.is_some_and(|id| !ids.contains(&id)))
                {
                    notes.push(format!(
                        "第 {} 条标注未显示，请检查视向、范围、隐藏状态和剖切位置",
                        i + 1
                    ));
                }
            }
        }
        notes
    }
    pub(super) fn audit_sheet_basis(&self)->(bool,Vec<String>){
        let hidden=std::collections::HashSet::new();
        if !self.drawing.book_mode{
            let scene=self.drawing.scene(&self.doc,&hidden,self.doc.entities.len());
            return (!scene.hits.is_empty(),self.check_sheet_scene_for(&self.drawing,&scene,&hidden,self.doc.entities.len()));
        }
        let mut all=true;let mut notes=Vec::new();
        if let Some(e)=&self.drawing.issue_error{notes.push(format!("图纸册档案异常：{e}"));all=false;}
        if self.drawing.duplicate_numbers(){notes.push("图纸册图号重复，须明确唯一图号".into());}
        for s in self.drawing.book_entries(){
            let d=s.as_drawing();let scene=d.scene(&self.doc,&hidden,self.doc.entities.len());
            all&=!scene.hits.is_empty();
            for issue in self.check_sheet_scene_for(&d,&scene,&hidden,self.doc.entities.len()){notes.push(format!("{} · {}",Drawing::book_label(&s.sheet,s.id()),issue));}
        }
        (all,notes)
    }
    pub(super) fn drawing_book_ready(&self)->bool{!self.drawing.book_mode||{let (all,notes)=self.audit_sheet_basis();all&&notes.is_empty()}}
    pub(super) fn drawing_book_evidence(&self)->Option<serde_json::Value>{
        if !self.drawing.book_mode{return None;}
        Some(serde_json::json!({"sheet_count":self.drawing.sheet_archive.len()+1,"integrity_error":self.drawing.issue_error,"sheets":self.drawing.book_refs().iter().map(|(s,b)|serde_json::json!({"id":b.id(),"number":s.number,"title":s.title,"scope":s.scope,"revision":b.revision,"frozen_records":b.records.len()})).collect::<Vec<_>>()}))
    }
    pub(super) fn canonical_drawing_book(&self)->Option<serde_json::Value>{
        if self.drawing.book_mode&&self.drawing.issue_error.is_none(){Some(serde_json::to_value(self.drawing.book_entries()).expect("serializable book"))}else{None}
    }
    pub(super) fn sheet_issues(&self) -> Vec<String> {
        self.check_sheet_scene(&self.drawing.scene(
            &self.doc,
            &self.hidden_ids,
            self.rollback_limit,
        ))
    }
    pub(super) fn has_visible_drawing_geometry(&self)->bool{!self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit).hits.is_empty()}
    pub(super) fn drawing_geometry_ready(&self)->bool{
        let scene=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);
        scene.geometry_issues.is_empty()&&!scene.section_stale&&(!scene.views.iter().any(|f|f.kind.section())||scene.hits.iter().any(|h|h.view.section()))
    }
    pub(super) fn has_stale_drawing_dimensions(&self)->bool{let s=self.drawing.scene(&self.doc,&self.hidden_ids,self.rollback_limit);!s.stale_dimensions.is_empty()||!s.stale_leaders.is_empty()}
    pub(super) fn inspect_sheet(&mut self) {
        let notes = self.sheet_issues();
        self.show_report(
            "工程图出图检查",
            if notes.is_empty() {
                format!(
                    "图号 {} · {} 条标注 · 未发现缺失关联或投影裁切",
                    self.drawing.sheet.number,
                    self.drawing.sheet.marks.len()
                )
            } else {
                notes.join("\n")
            },
        );
    }
    fn relink_mark(&mut self, i: usize, old_id: Uuid, new_id: Uuid) -> Result<(), &'static str> {
        if self.drawing.has_pending_edit()||self.proposal_has_pending(){return Err("请先完成或取消图纸候选；原候选保留");}
        if self.doc.entities.iter().any(|e| e.id == old_id) {
            return Err("原关联仍有效");
        }
        if !self.doc.entities.iter().any(|e| e.id == new_id) {
            return Err("替代构件不存在");
        }
        let previous = self.drawing.sheet.clone();
        let mark = self.drawing.sheet.marks.get_mut(i).ok_or("标注不存在")?;
        if mark.anchors.iter().any(|a|a.entity==Some(old_id)&&a.binding.is_some()){return Err("旧关联顶点不能自动转接至不同实体，请重新取点");}
        if !mark.anchors.iter().any(|a| a.entity == Some(old_id)) {
            return Err("标注不包含此关联");
        }
        for a in &mut mark.anchors {
            if a.entity == Some(old_id) {
                a.entity = Some(new_id);
            }
        }
        if self.drawing.sheet.scope == Some(old_id) {
            self.drawing.sheet.scope = Some(new_id);
        }
        let scene = self
            .drawing
            .scene(&self.doc, &self.hidden_ids, self.rollback_limit);
        let mark = &self.drawing.sheet.marks[i];
        let valid = mark
            .anchors
            .iter()
            .filter(|a| a.entity == Some(new_id))
            .all(|a| {
                scene
                    .point(a)
                    .zip(scene.frame(a.view))
                    .is_some_and(|(pt, f)| f.window.expand(0.1).contains(pt))
            });
        if !valid {
            self.drawing.sheet = previous;
            return Err("替代构件在原视图不可见，未修改标注");
        }
        self.drawing.save_change(previous, &mut self.doc);
        Ok(())
    }
}

#[test]
fn repair_and_undo_orphan_dimension() {
    let mut a = EngCraftDesktopApp::initial();
    a.doc.entities[0].category=EntityCategory::BimSlab;
    a.doc.entities[0].name="Synthetic rectangular relink fixture".into();a.recompute_all();
    let old = Uuid::new_v4();
    let new = a.doc.entities[0].id;
    a.drawing.sheet.views_inserted=true;
    a.drawing.sheet.number="GA-001".into();
    a.drawing.sheet.scope = Some(old);
    a.drawing.sheet.marks.push(Mark {
        kind: Tool::Dim,
        anchors: vec![
            Anchor {
                view: View::Top,
                entity: Some(old),
                xy: [0., 0.],
                binding:None,
            },
            Anchor {
                view: View::Top,
                entity: Some(old),
                xy: [1., 0.],
                binding:None,
            },
        ],
        at: [0., 0.],
        text: String::new(),
        axis: 1,
    });
    let before = a.drawing.sheet.clone();
    a.export_dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    a.export_sheet(true);
    assert!(!a.export_dir.exists());
    a.hidden_ids.insert(new);
    assert!(a.relink_mark(0, old, new).is_err());
    assert_eq!(before, a.drawing.sheet);
    a.hidden_ids.clear();
    a.relink_mark(0, old, new).unwrap();
    assert!(a.sheet_issues().is_empty(), "{:?}", a.sheet_issues());
    a.export_sheet(true);
    let path = a.export_dir.join("drawing_A3.svg");
    assert!(std::fs::read_to_string(&path).unwrap().contains("<svg"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(&a.export_dir).unwrap();
    a.drawing.history(false, &mut a.doc);
    assert_eq!(a.drawing.sheet, before);
    a.drawing.history(true, &mut a.doc);
    assert_eq!(a.drawing.sheet.scope, Some(new));
}

#[test]
fn drawing_i18n_actual_english_insert_and_issue_controls(){
    let mut a=EngCraftDesktopApp::initial();a.switch_module(ModuleId::Drawing2D);assert!(!a.drawing.sheet.views_inserted);let d=serde_json::to_value(&a.doc).unwrap();crate::compact_ui_tests::capture(&mut a,"UI02A_03_zh_blank");a.toggle_ui_language(&egui::Context::default());assert_eq!(serde_json::to_value(&a.doc).unwrap(),d);crate::compact_ui_tests::capture(&mut a,"UI02A_03_en_blank");
    let ctx=egui::Context::default();install_solidworks_theme(&ctx);crate::compact_ui_tests::full_click(&mut a,&ctx,"Standard views");assert!(a.drawing.sheet.views_inserted);assert!(a.has_visible_drawing_geometry());
    crate::compact_ui_tests::click(&mut a,"Dimensions");assert_eq!(a.drawing.group,2);crate::compact_ui_tests::capture(&mut a,"UI02A_03_en_dimensions");
    crate::compact_ui_tests::click(&mut a,"Issue history");assert_eq!(a.drawing.group,4);crate::compact_ui_tests::capture(&mut a,"UI02A_03_en_issue");let snapshot=serde_json::to_value(&a.doc).unwrap();a.toggle_ui_language(&egui::Context::default());assert_eq!(serde_json::to_value(&a.doc).unwrap(),snapshot);crate::compact_ui_tests::capture(&mut a,"UI02A_03_zh_issue");
}
