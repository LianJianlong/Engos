//! Native egui Graphics Area (Authentic SOLIDWORKS 2025/2026 Visuals + Autodesk 3D Spatial Controls):
//! - Spatial Mouse & Hotkey Logic: AUTODESK Series (Fusion / Inventor / AutoCAD / Revit)
//!     * Middle-Mouse Drag       = Pan (also F2 + Left Drag)
//!     * Shift + Middle Drag     = 3D Orbit (also F4 + Left Drag / Alt + Left Drag)
//!     * Mouse Wheel             = Zoom
//!     * Double-Click Middle / F6 = Home / Zoom Extents
//!     * Left-Mouse Drag         = Window Selection (L->R Blue Solid) & Crossing Selection (R->L Green Dashed)
//!     * Hotkeys: L (Sketch), E (Extrude), M (Properties), I (QTO Inspect), Esc (Cancel)
//! - Graphics Area Overlays & Modes: Authentic SOLIDWORKS 2025/2026 Visual Grammar
//!     * 3 Point Faded Soft Studio Backdrop (Light Cool-Silver to Pure White)
//!     * Translucent Icon-Only Heads-Up View Toolbar (Zoom Fit, Section View, View Orientation, Quad View, Display Style, Hide/Show, Scene, 2D Drawing)
//!     * Selection Breadcrumbs (Top-Left) & Flyout FeatureManager Tree (when PropertyManager is active)
//!     * Confirmation Corner ✓/× (Top-Right, D key) & Autodesk ViewCube (when idle)
//!     * Reference Triad (Bottom-Left) + Model Origin (0,0,0) + Dynamic Callouts
//!     * 2D Engineering Drawing Sheet Mode (ISO A3 Frame, Title Block, 3-View Orthographic + BOM Table)

use crate::icons::{paint_icon, sw_icon_btn, SwIcon};
use crate::theme::{SW_BLUE, SW_BORDER, SW_ERR};
mod navigation;
mod section;
use egui::{
    Align2, Color32, FontId, Mesh, Pos2, Rect, Rounding, Sense, Shape, Stroke, Ui, Vec2,
};
use eng_bim::{EngineeringEntity, EntityCategory};
use eng_sim::SimulationResult;
use eng_tags::TagClassification;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayStyle {
    ShadedWithEdges,
    Wireframe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportMode {
    Single3D,
    QuadView3D,
    Drawing2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneBackground {
    ClassicBlue, // Authentic SOLIDWORKS "3 Point Faded" default studio scene
    PlainWhite,
    StudioDark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportAction {
    None,
    SelectEntity(Uuid),
    SketchBounds([i64;4]),
    SketchLine([i64;4]),
    StartLine,
    ConfirmActiveCommand,
    CancelActiveCommand,
    EditEntityProperties(Uuid),
    AssignTags(Uuid),
    RunStructuralSim(Uuid),
    RunPareto(Uuid),
    StartExtrudeCommand,
    StartSketchCommand,
    InspectQto,
    OpenSheet,
    OpenAppearancesPane,
}

#[derive(Debug, Clone, Copy)]
pub struct GhostPreviewBox {
    pub x_mm: f32,
    pub y_mm: f32,
    pub z_mm: f32,
    pub l_mm: f32,
    pub w_mm: f32,
    pub h_mm: f32,
}

pub struct ViewportState {
    pub smooth: bool,
    turn: Option<(f32,f32)>,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: Vec2,
    pub display_style: DisplayStyle,
    pub mode: ViewportMode,
    pub scene_bg: SceneBackground,
    pub show_grid: bool,
    pub show_origin: bool,
    pub highlight_drafts: bool,
    pub changes: Option<HashSet<Uuid>>,
    pub motion_paths:Vec<Vec<eng_core::FixedPoint3D>>,
    pub motion_markers:Vec<eng_core::FixedPoint3D>,
    pub motion_fit_points:Vec<eng_core::FixedPoint3D>,
    pub section_view_enabled: bool,
    pub section_z_mm: f32,
    pub section_axis:usize, pub section_angle:f32,
    pub exploded_view: bool,
    pub show_fea_mesh: bool,
    pub show_ref_planes: bool,
    pub flyout_tree_expanded: bool,
    pub cursor_mm: (i64, i64),
    pub confirm_corner_override: Option<Pos2>,
    pub context_menu_entity: Option<(Uuid, Pos2)>,
    /// Autodesk Left-Drag selection box: (start_pos, current_pos)
    pub marquee: Option<(Pos2, Pos2)>,
    pub last_middle_click_time: f64,
    pub fit_next: bool,
    pub focus_requested:bool,
    pub rectangle_centered: Option<bool>,
    pub line: bool,
    pub first_corner: Option<Pos2>,
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            smooth:true,turn:None,
            yaw: -std::f32::consts::FRAC_PI_4,
            pitch: (1.0_f32/3.0_f32.sqrt()).asin(),
            zoom: 0.036,
            pan: Vec2::new(0.0, 20.0),
            display_style: DisplayStyle::ShadedWithEdges,
            mode: ViewportMode::Single3D,
            scene_bg: SceneBackground::ClassicBlue,
            show_grid: false, // Clean SOLIDWORKS default: no noisy grid unless toggled
            show_origin: false,
            highlight_drafts: true,
            changes: None,
            motion_paths:vec![],motion_markers:vec![],motion_fit_points:vec![],
            section_view_enabled: false,
            section_z_mm: 2800.0, section_axis:2,section_angle:0.,
            exploded_view: false,
            show_fea_mesh: false,
            show_ref_planes: false,
            flyout_tree_expanded: false,
            cursor_mm: (0, 0),
            confirm_corner_override: None,
            context_menu_entity: None,
            marquee: None,
            last_middle_click_time: -10.0,
            fit_next: true,
            focus_requested:false,
            rectangle_centered: None,
            line:false,
            first_corner: None,
        }
    }
}

impl ViewportState {
    pub fn section_settings(&mut self,ui:&mut Ui){
        ui.horizontal(|ui|{
            for (i,label) in ["YZ","XZ","XY"].iter().enumerate(){ui.selectable_value(&mut self.section_axis,i,*label);}
        });
        ui.add(egui::DragValue::new(&mut self.section_z_mm).speed(10.).prefix(crate::localize::tr(ui.ctx(),"深度 ")).suffix(" mm"));
        ui.add(egui::Slider::new(&mut self.section_angle,-90.0..=90.0).text(crate::localize::tr(ui.ctx(),"倾角 °")));
        if self.section_axis!=2 || self.section_angle!=0. {ui.label(crate::localize::tr(ui.ctx(),"斜剖与竖剖按构件包围盒预览"));}
    }
    pub fn reset_home(&mut self) {
        self.orient([1,-1,1]);

    }
}

fn parse_hex_color(hex: &str) -> Color32 {
    let clean = hex.trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return Color32::from_rgb(r, g, b);
        }
    }
    Color32::from_rgb(168, 178, 190)
}

fn shade_color(c: Color32, factor: f32, alpha: u8) -> Color32 {
    let r = ((c.r() as f32) * factor).clamp(0.0, 255.0) as u8;
    let g = ((c.g() as f32) * factor).clamp(0.0, 255.0) as u8;
    let b = ((c.b() as f32) * factor).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn paint_scene_background(painter: &egui::Painter, rect: Rect, bg: SceneBackground) {
    let mut mesh = Mesh::default();
    // Authentic SOLIDWORKS "3 Point Faded" studio lighting backdrop
    let (top_col, mid_col, bot_col) = match bg {
        SceneBackground::ClassicBlue => (
            Color32::from_rgb(206, 218, 232),
            Color32::from_rgb(242, 246, 250),
            Color32::from_rgb(255, 255, 255),
        ),
        SceneBackground::PlainWhite => (
            Color32::from_rgb(248, 250, 252),
            Color32::WHITE,
            Color32::WHITE,
        ),
        SceneBackground::StudioDark => (
            Color32::from_rgb(38, 46, 58),
            Color32::from_rgb(56, 66, 80),
            Color32::from_rgb(76, 86, 102),
        ),
    };
    let mid_y = rect.top() + rect.height() * 0.48;
    let idx0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(Pos2::new(rect.left(), rect.top()), top_col);
    mesh.colored_vertex(Pos2::new(rect.right(), rect.top()), top_col);
    mesh.colored_vertex(Pos2::new(rect.right(), mid_y), mid_col);
    mesh.colored_vertex(Pos2::new(rect.left(), mid_y), mid_col);
    mesh.colored_vertex(Pos2::new(rect.right(), rect.bottom()), bot_col);
    mesh.colored_vertex(Pos2::new(rect.left(), rect.bottom()), bot_col);
    mesh.add_triangle(idx0, idx0 + 1, idx0 + 2);
    mesh.add_triangle(idx0, idx0 + 2, idx0 + 3);
    mesh.add_triangle(idx0 + 3, idx0 + 2, idx0 + 4);
    mesh.add_triangle(idx0 + 3, idx0 + 4, idx0 + 5);
    painter.add(Shape::mesh(mesh));
}

#[allow(clippy::too_many_arguments)]
// Only finite, nondegenerate projected faces reach egui's antialias tessellator.
// Orthographic edge-on faces have no area; paint a line instead of a zero-area polygon.
pub(super) fn safe_face(painter:&egui::Painter, mut pts:Vec<Pos2>, fill:Color32, stroke:Stroke) {
    if pts.iter().any(|p|!p.x.is_finite()||!p.y.is_finite()){return;}
    pts.dedup_by(|a,b|a.distance_sq(*b)<=1e-8);
    if pts.len()>1 && pts[0].distance_sq(*pts.last().unwrap())<=1e-8{pts.pop();}
    if pts.len()<2{return;}
    let area=pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a,b)|{
        let a=*a-pts[0];let b=*b-pts[0];a.x*b.y-a.y*b.x
    }).sum::<f32>();
    if pts.len()>=3 && area.is_finite() && area.abs()>1e-5 {
        // Filled cap triangles share edges; a mesh avoids antialias seams
        // inside a planar triangulated material surface.
        if pts.len()==3 && stroke.width==0. && fill.a()>0 {
            let mut mesh=Mesh::default();for p in pts{mesh.colored_vertex(p,fill);}mesh.add_triangle(0,1,2);
            painter.add(Shape::mesh(mesh));
        }else{painter.add(Shape::convex_polygon(pts,fill,stroke));}
    }else if stroke.width>0. {
        for pair in pts.windows(2){if pair[0].distance_sq(pair[1])>1e-8{painter.line_segment([pair[0],pair[1]],stroke);}}
    }
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum GeometryDisplay { Solid, Envelope, Reference, Invalid }
fn geometry_display(e:&EngineeringEntity)->GeometryDisplay{
    use eng_bim::ReferenceGeometryStatus::*;
    use GeometryDisplay::*;
    // Same physical dimension bounds as QTO; viewport local-coordinate
    // guard also prevents catastrophic f32 precision loss for broken records.
    if [e.dims.length,e.dims.width,e.dims.height].iter().any(|d|!(1..=10_000_000_000_000).contains(&d.as_nm()))
        || [e.origin.x,e.origin.y,e.origin.z].iter().any(|d|d.as_nm().unsigned_abs()>10_000_000_000_000_000){return Invalid;}
    match eng_bim::reference_geometry_status(e){
        InvalidProvenance=>return Invalid,
        ReferenceMesh=>return if crate::exchange::valid_view_mesh(e){Reference}else{Invalid},
        ReferenceEnvelope|LegacySuspect=>return Reference,
        Native=>{}
    }
    let Ok(trace)=eng_qto::measurement_trace(e) else{return Invalid};
    if e.cylinder.is_some(){if verified_kernel_surface(e){Solid}else{Envelope}}
    else if trace.physical_net_volume_m3.is_none(){Envelope}
    else if !e.openings.is_empty()&&e.openings.len()>64{Envelope}
    else{Solid}
}
fn verified_kernel_surface(e:&EngineeringEntity)->bool{eng_bim::KernelBrepEvidence::from_entity(e).ok().flatten().is_some_and(|ev|ev.display_mesh.as_ref().is_some_and(|m|m.verified_points(e,ev.volume_mm3).is_ok()))}
fn geometry_label(painter:&egui::Painter,at:Pos2,e:&EngineeringEntity,kind:GeometryDisplay){
    use GeometryDisplay::*;
    let (label,col)=match kind{
        Invalid=>("无效几何 · 树中复核或移除",SW_ERR),
        Reference=>(if eng_bim::legacy_vertical_tank(e){"旧立罐轴向待核 · 非核定实体"}else if eng_bim::legacy_box_girder(e){"旧箱梁截面待核 · 非核定实体"}else{"参照 · 非实体"},Color32::from_rgb(125,75,15)),
        Envelope=>("仅包络 · 非真实轮廓",Color32::from_rgb(125,75,15)),
        Solid=>return,
    };
    painter.text(at,Align2::CENTER_BOTTOM,format!("{} | {}",crate::localize::tr(painter.ctx(),label),e.name),FontId::proportional(11.),col);
}
fn render_3d_scene_in_rect(
    painter: &egui::Painter,
    rect: Rect,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    display_style: DisplayStyle,
    show_grid: bool,
    show_origin: bool,
    highlight_drafts: bool,
    changes: Option<&HashSet<Uuid>>,
    section_z_mm: Option<section::Plane>,
    exploded_view: bool,
    show_fea_mesh: bool,
    show_ref_planes: bool,
    entities: &[EngineeringEntity],
    hidden_ids: &HashSet<Uuid>,
    transparent_ids: &HashSet<Uuid>,
    rollback_limit: usize,
    selected_id: Option<Uuid>,
    active_day: Option<i32>,
    sim_result: Option<&SimulationResult>,
    ghost_preview: Option<GhostPreviewBox>,
) -> Vec<(Uuid, Rect, f32)> {
    let cx = rect.center().x + pan.x;
    let cy = rect.center().y + pan.y;
    let center_w = (8000.0_f32, 5000.0_f32, 1800.0_f32);
    let cos_y = yaw.cos();
    let sin_y = yaw.sin();
    let cos_p = pitch.cos();
    let sin_p = pitch.sin();

    let project = |x_mm: f32, y_mm: f32, z_mm: f32| -> (Pos2, f32) {
        let dx = x_mm - center_w.0;
        let dy = y_mm - center_w.1;
        let dz = z_mm - center_w.2;
        let rx = dx * cos_y - dy * sin_y;
        let ry = dx * sin_y + dy * cos_y;
        let rz = dz * cos_p + ry * sin_p;
        let depth = ry * cos_p - dz * sin_p;
        (Pos2::new(cx + rx * zoom, cy - rz * zoom), depth)
    };

    // A blank project has no ground plane.
    if !entities.is_empty() {
        let s0 = project(-1200.0, -1200.0, -610.0).0;
        let s1 = project(17200.0, -1200.0, -610.0).0;
        let s2 = project(17200.0, 11200.0, -610.0).0;
        let s3 = project(-1200.0, 11200.0, -610.0).0;
        safe_face(painter,vec![s0,s1,s2,s3],Color32::from_rgba_unmultiplied(15,23,42,14),Stroke::NONE);
    }

    // Optional CAD Floor Grid
    if show_grid {
        let grid_stroke = Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(100, 116, 139, 40));
        for g in (-2000..=18000).step_by(2000) {
            let (a, _) = project(g as f32, -2000.0, 0.0);
            let (b, _) = project(g as f32, 12000.0, 0.0);
            painter.line_segment([a, b], grid_stroke);
        }
        for g in (-2000..=12000).step_by(2000) {
            let (a, _) = project(-2000.0, g as f32, 0.0);
            let (b, _) = project(18000.0, g as f32, 0.0);
            painter.line_segment([a, b], grid_stroke);
        }
    }

    // Optional SOLIDWORKS Reference Planes (Front / Top / Right translucent blue planes)
    if show_ref_planes {
        let plane_fill = Color32::from_rgba_unmultiplied(59, 130, 246, 26);
        let plane_stroke = Stroke::new(1.1_f32, SW_BLUE);
        let top_pts = vec![
            project(-1500.0, -1500.0, 0.0).0,
            project(17500.0, -1500.0, 0.0).0,
            project(17500.0, 11500.0, 0.0).0,
            project(-1500.0, 11500.0, 0.0).0,
        ];
        let front_pts = vec![
            project(-1500.0, 5000.0, -1000.0).0,
            project(17500.0, 5000.0, -1000.0).0,
            project(17500.0, 5000.0, 6200.0).0,
            project(-1500.0, 5000.0, 6200.0).0,
        ];
        safe_face(painter,top_pts,plane_fill,plane_stroke);
        safe_face(painter,front_pts,plane_fill,plane_stroke);
        let lbl_p = project(17400.0, 5000.0, 6000.0).0;
        painter.text(lbl_p, Align2::RIGHT_TOP,crate::localize::tr(painter.ctx(),"前视基准面"), FontId::proportional(10.0), SW_BLUE);
    }

    // Official SOLIDWORKS Model Origin (0,0,0) blue star marker
    if show_origin {
        let (o0, _) = project(0.0, 0.0, 0.0);
        let (ox, _) = project(1300.0, 0.0, 0.0);
        let (oy, _) = project(0.0, 1300.0, 0.0);
        let (oz, _) = project(0.0, 0.0, 1300.0);
        let orig_col = SW_BLUE;
        painter.line_segment([o0, ox], Stroke::new(1.4_f32, orig_col));
        painter.line_segment([o0, oy], Stroke::new(1.4_f32, orig_col));
        painter.line_segment([o0, oz], Stroke::new(1.4_f32, orig_col));
        painter.circle_stroke(o0, 3.8, Stroke::new(1.3_f32, orig_col));
    }

    // Solids filtered by Rollback Bar, Display Pane Hide/Show, 4D Timeline, Section View, and Exploded View
    let mut items: Vec<(&EngineeringEntity, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32)> = entities
        .iter()
        .take(rollback_limit)
        .filter(|e| !hidden_ids.contains(&e.id))
        .filter(|e| match active_day {
            None => true,
            Some(day) => e.time.is_active_at(day),
        })
        .enumerate()
        .filter_map(|(i, e)| {
            let base_ox = e.origin.x.as_nm() as f32 / 1e6;
            let base_oy = e.origin.y.as_nm() as f32 / 1e6;
            let base_oz = e.origin.z.as_nm() as f32 / 1e6;
            let lx = e.dims.length.as_nm() as f32 / 1e6;
            let ly = e.dims.width.as_nm() as f32 / 1e6;
            let mut lz = e.dims.height.as_nm() as f32 / 1e6;

            let (ox, oy, oz) = if exploded_view {
                let cx_e = base_ox + lx * 0.5 - 8000.0;
                let cy_e = base_oy + ly * 0.5 - 5000.0;
                let z_lift = match e.category {
                    EntityCategory::SiteEarthworks => -900.0,
                    EntityCategory::BimSlab => 0.0,
                    EntityCategory::BimColumn | EntityCategory::BimWall => 1200.0,
                    EntityCategory::MepSkidFrame
                    | EntityCategory::MepEquipment
                    | EntityCategory::MepPipe
                    | EntityCategory::MepDuct
                    | EntityCategory::MepCableTray => 2400.0 + (i as f32 * 180.0),
                    _ => 3400.0 + (i as f32 * 150.0),
                };
                (base_ox + cx_e * 0.28, base_oy + cy_e * 0.28, base_oz + z_lift)
            } else {
                (base_ox, base_oy, base_oz)
            };

            if let Some(cut_z) = section_z_mm.filter(|_|geometry_display(e)!=GeometryDisplay::Invalid).filter(|p|p.axis==2 && p.angle==0.).map(|p|p.depth) {
                if oz >= cut_z {
                    return None;
                }
                if oz + lz > cut_z {
                    lz = cut_z - oz;
                }
            }
            let (_, depth) = project(ox + lx * 0.5, oy + ly * 0.5, oz + lz * 0.5);
            Some((e, ox, oy, oz, lx, ly, lz, depth, base_ox, base_oy, base_oz))
        })
        .collect();
    items.sort_by(|a, b| b.7.total_cmp(&a.7));

    let mut hitboxes: Vec<(Uuid, Rect, f32)> = Vec::new();

    for (e, ox, oy, oz, lx, ly, lz, depth, base_ox, base_oy, base_oz) in items {
        let kind=if e.cylinder.is_some()&&section_z_mm.is_some()&&verified_kernel_surface(e){GeometryDisplay::Envelope}else{geometry_display(e)};
        if kind==GeometryDisplay::Invalid{
            // Use an on-screen marker, not invented solid geometry. Stable entity
            // identity remains selectable and retained in project/tree.
            let (mut at,depth)=project(base_ox,base_oy,base_oz);
            let mx=(rect.width()*0.4).min(85.);let my=(rect.height()*0.4).min(115.);
            at.x=at.x.clamp(rect.left()+mx,rect.right()-mx);
            at.y=at.y.clamp(rect.top()+my,rect.bottom()-(rect.height()*0.2).min(30.));
            let mark=Rect::from_center_size(at,Vec2::splat(18.));
            painter.circle_stroke(at,9.,Stroke::new(2_f32,SW_ERR));
            painter.line_segment([at-Vec2::new(6.,6.),at+Vec2::new(6.,6.)],Stroke::new(2_f32,SW_ERR));
            painter.line_segment([at-Vec2::new(6.,-6.),at+Vec2::new(6.,-6.)],Stroke::new(2_f32,SW_ERR));
            geometry_label(painter,at-Vec2::new(0.,13.),e,kind);
            hitboxes.push((e.id,mark,depth));
            continue;
        }
        let is_selected = selected_id == Some(e.id);
        // Independent materialized occurrences have no commercial tag by design;
        // never paint them as unclassified design drafts or fake clashes.
        let is_occurrence = e.property_overrides.get("assembly.scene_occurrence").is_some_and(|v|v=="true");
        let is_draft = matches!(e.classification, TagClassification::Draft)&&!is_occurrence;
        let is_sim_target = sim_result.map(|s| s.entity_id == e.id).unwrap_or(false);
        let is_transparent = transparent_ids.contains(&e.id);
        let is_sectioned = section_z_mm
            .map(|plane| {
                let cz=plane.depth;
                let full_z = oz + e.dims.height.as_nm() as f32 / 1e6;
                full_z > cz
            })
            .unwrap_or(false);

        if exploded_view {
            let (p_from, _) = project(base_ox + lx * 0.5, base_oy + ly * 0.5, base_oz + lz * 0.5);
            let (p_to, _) = project(ox + lx * 0.5, oy + ly * 0.5, oz + lz * 0.5);
            painter.line_segment(
                [p_from, p_to],
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 102, 204, 140)),
            );
        }

        let corners = [
            project(ox, oy, oz),
            project(ox + lx, oy, oz),
            project(ox + lx, oy + ly, oz),
            project(ox, oy + ly, oz),
            project(ox, oy, oz + lz),
            project(ox + lx, oy, oz + lz),
            project(ox + lx, oy + ly, oz + lz),
            project(ox, oy + ly, oz + lz),
        ];

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (p, _) in &corners {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
        let base_col = if is_sim_target {
            if sim_result.map(|s| s.passed).unwrap_or(true) {
                Color32::from_rgb(245, 158, 11)
            } else {
                Color32::from_rgb(220, 38, 38)
            }
        } else if is_selected {
            Color32::from_rgb(138, 194, 248)
        } else if changes.is_some_and(|ids|ids.contains(&e.id)) {
            Color32::from_rgb(255,145,20)
        } else if is_draft && highlight_drafts && changes.is_none() {
            Color32::from_rgb(228, 72, 92)
        } else {
            parse_hex_color(&e.color_hex)
        };

        let alpha = if is_transparent {
            64
        } else if is_draft {
            105
        } else if e.category == EntityCategory::SiteEarthworks {
            175
        } else {
            245
        };

        if let Some(plane)=section_z_mm.filter(|p|p.axis!=2 || p.angle!=0.) {
            geometry_label(painter,Pos2::new((min_x+max_x)*0.5,min_y),e,if kind==GeometryDisplay::Reference{kind}else{GeometryDisplay::Envelope});
            let vertices=[(0.,0.,0.),(1.,0.,0.),(1.,1.,0.),(0.,1.,0.),(0.,0.,1.),(1.,0.,1.),(1.,1.,1.),(0.,1.,1.)].map(|(x,y,z)|[ox+x*lx,oy+y*ly,oz+z*lz]);
            let edge=Stroke::new(1.0_f32,if is_selected{SW_BLUE}else{crate::SW_TEXT});
            if let Some((bounds,z))=plane.draw(vertices,project,painter,Color32::from_rgba_unmultiplied(base_col.r(),base_col.g(),base_col.b(),alpha),edge,true){
                hitboxes.push((e.id,bounds,z));
            }
            continue;
        }
        hitboxes.push((
            e.id,
            Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y)),
            depth,
        ));

        if kind!=GeometryDisplay::Solid{geometry_label(painter,Pos2::new((min_x+max_x)*0.5,min_y),e,kind);}else if section_z_mm.is_none()&&verified_kernel_surface(e){painter.text(Pos2::new((min_x+max_x)*0.5,min_y),Align2::CENTER_BOTTOM,crate::localize::tr(painter.ctx(),"FreeCAD BRep表面网格（仅显示近似）"),FontId::proportional(11.),Color32::from_rgb(25,95,120));}
        if (kind==GeometryDisplay::Solid||kind==GeometryDisplay::Reference&&e.property_overrides.contains_key(crate::exchange::MESH)) && crate::cad::paint(e,painter,project,[ox,oy,oz],lz,
            Color32::from_rgba_unmultiplied(base_col.r(),base_col.g(),base_col.b(),if is_transparent {75} else {255}),
            display_style == DisplayStyle::Wireframe) {continue;}
        if kind==GeometryDisplay::Solid&&(e.cylinder.is_some()||e.property_overrides.contains_key("engcraft.profile.v1")||!e.openings.is_empty())
            ||kind==GeometryDisplay::Reference&&e.property_overrides.contains_key(crate::exchange::MESH){
            geometry_label(painter,Pos2::new((min_x+max_x)*0.5,min_y),e,GeometryDisplay::Invalid);
            continue;
        }
        let mut faces: [([usize; 4], f32, f32, bool); 6] = [
            ([0, 1, 2, 3], 0.74, 0.0, false),
            ([4, 5, 6, 7], 1.15, 0.0, true),
            ([0, 1, 5, 4], 0.96, 0.0, false),
            ([2, 3, 7, 6], 0.84, 0.0, false),
            ([1, 2, 6, 5], 1.04, 0.0, false),
            ([0, 3, 7, 4], 0.90, 0.0, false),
        ];
        for f in &mut faces {
            f.2 = (corners[f.0[0]].1 + corners[f.0[1]].1 + corners[f.0[2]].1 + corners[f.0[3]].1)
                * 0.25;
        }
        faces.sort_by(|a, b| b.2.total_cmp(&a.2));

        let edge_stroke = if is_selected {
            Stroke::new(1.8_f32, SW_BLUE)
        } else if is_draft {
            Stroke::new(1.2_f32, SW_ERR)
        } else if display_style == DisplayStyle::Wireframe {
            Stroke::new(1.0_f32, Color32::from_rgb(45, 58, 74))
        } else {
            Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(36, 44, 56, 195))
        };

        for (idx, shade, _, is_top_cap) in faces {
            let p0 = corners[idx[0]].0;
            let p1 = corners[idx[1]].0;
            let p2 = corners[idx[2]].0;
            let p3 = corners[idx[3]].0;
            let fill = if display_style == DisplayStyle::Wireframe || kind!=GeometryDisplay::Solid {
                Color32::TRANSPARENT
            } else if is_sectioned && is_top_cap {
                Color32::from_rgba_unmultiplied(234, 88, 12, 225)
            } else {
                shade_color(base_col, shade, alpha)
            };
            safe_face(painter,vec![p0,p1,p2,p3],fill,edge_stroke);

            // Optional visual grid overlay only; this is not finite element mesh or stress data.
            if show_fea_mesh {
                let mesh_s = Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(15, 23, 42, 130));
                let m01 = Pos2::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
                let m12 = Pos2::new((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
                let m23 = Pos2::new((p2.x + p3.x) * 0.5, (p2.y + p3.y) * 0.5);
                let m30 = Pos2::new((p3.x + p0.x) * 0.5, (p3.y + p0.y) * 0.5);
                painter.line_segment([p0, p2], mesh_s);
                painter.line_segment([m01, m23], mesh_s);
                painter.line_segment([m12, m30], mesh_s);
                painter.line_segment([m01, m12], mesh_s);
                painter.line_segment([m23, m30], mesh_s);
            }
        }
    }

    // Section Plane translucent indicator outline
    if let Some(cz) = section_z_mm.filter(|p|p.axis==2 && p.angle==0.).map(|p|p.depth) {
        let p0 = project(-1000.0, -1000.0, cz).0;
        let p1 = project(17000.0, -1000.0, cz).0;
        let p2 = project(17000.0, 11000.0, cz).0;
        let p3 = project(-1000.0, 11000.0, cz).0;
        safe_face(painter, vec![p0,p1,p2,p3],Color32::from_rgba_unmultiplied(234,88,12,22),Stroke::new(1.3_f32,Color32::from_rgb(234,88,12)));
    }

    // Live Feature Preview Ghost: malformed input must not create tessellation.
    let valid_ghost=ghost_preview.filter(|g|[g.x_mm,g.y_mm,g.z_mm,g.l_mm,g.w_mm,g.h_mm].iter().all(|v|v.is_finite()&&v.abs()<=10_000_000.)&&[g.l_mm,g.w_mm,g.h_mm].iter().all(|v|*v>0.));
    if ghost_preview.is_some()&&valid_ghost.is_none(){
        painter.text(rect.center(),Align2::CENTER_CENTER,crate::localize::tr(painter.ctx(),"无效预览尺寸 · 请修正输入"),FontId::proportional(14.),SW_ERR);
    }
    if let Some(g)=valid_ghost {
        let gc = [
            project(g.x_mm, g.y_mm, g.z_mm),
            project(g.x_mm + g.l_mm, g.y_mm, g.z_mm),
            project(g.x_mm + g.l_mm, g.y_mm + g.w_mm, g.z_mm),
            project(g.x_mm, g.y_mm + g.w_mm, g.z_mm),
            project(g.x_mm, g.y_mm, g.z_mm + g.h_mm),
            project(g.x_mm + g.l_mm, g.y_mm, g.z_mm + g.h_mm),
            project(g.x_mm + g.l_mm, g.y_mm + g.w_mm, g.z_mm + g.h_mm),
            project(g.x_mm, g.y_mm + g.w_mm, g.z_mm + g.h_mm),
        ];
        let ghost_fill = Color32::from_rgba_unmultiplied(250, 204, 21, 110);
        let ghost_stroke = Stroke::new(1.5_f32, Color32::from_rgb(202, 138, 4));
        for idx in [
            [0, 1, 2, 3],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [1, 2, 6, 5],
            [0, 3, 7, 4],
        ] {
            let pts = vec![gc[idx[0]].0, gc[idx[1]].0, gc[idx[2]].0, gc[idx[3]].0];
            safe_face(painter,pts,ghost_fill,ghost_stroke);
        }
        let callout_anchor = gc[6].0;
        let callout_pos = Pos2::new(callout_anchor.x + 28.0, callout_anchor.y - 24.0);
        painter.line_segment([callout_anchor, callout_pos], Stroke::new(1.1_f32, Color32::from_rgb(180, 83, 9)));
        let callout_txt = format!(
            "D1={}mm  D2={}mm  H={}mm",
            g.l_mm as i64, g.w_mm as i64, g.h_mm as i64
        );
        let g_galley = painter.layout_no_wrap(callout_txt, FontId::monospace(10.0), Color32::from_rgb(120, 53, 15));
        let box_r = Rect::from_min_size(callout_pos, g_galley.size() + Vec2::new(10.0, 6.0));
        painter.rect(box_r, Rounding::same(2.0), Color32::from_rgb(254, 249, 195), Stroke::new(1.0_f32, Color32::from_rgb(202, 138, 4)));
        painter.galley(box_r.min + Vec2::new(5.0, 3.0), g_galley, Color32::BLACK);
    }

    hitboxes
}

#[allow(clippy::too_many_arguments)]
pub fn show_viewport(
    ui: &mut Ui,
    vp: &mut ViewportState,
    project_code: &str,
    sketches: &[eng_core::Sketch2D],
    entities: &[EngineeringEntity],
    hidden_ids: &HashSet<Uuid>,
    transparent_ids: &HashSet<Uuid>,
    rollback_limit: usize,
    selected_id: Option<Uuid>,
    active_day: Option<i32>,
    sim_result: Option<&SimulationResult>,
    active_command_label: Option<&str>,
    ghost_preview: Option<GhostPreviewBox>,
    property_manager_open: bool,
) -> ViewportAction {
    if ![vp.yaw,vp.pitch,vp.zoom,vp.pan.x,vp.pan.y].iter().all(|v|v.is_finite())||vp.zoom<=0.{
        vp.yaw=-std::f32::consts::FRAC_PI_4;vp.pitch=0.6;vp.zoom=0.036;vp.pan=Vec2::ZERO;vp.turn=None;vp.fit_next=true;
    }
    if vp.advance_turn(ui.input(|i|i.stable_dt)) {ui.ctx().request_repaint();}
    let mut action = ViewportAction::None;

    let avail = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(avail.x.max(200.0), avail.y.max(200.0)),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);

    let pivot = selected_id.and_then(|id| entities.iter().find(|e| e.id == id && !hidden_ids.contains(&id)))
        .map(|e| [
            (e.origin.x.as_nm() as f32 + e.dims.length.as_nm() as f32 * 0.5)/1e6-8000.,
            (e.origin.y.as_nm() as f32 + e.dims.width.as_nm() as f32 * 0.5)/1e6-5000.,
            (e.origin.z.as_nm() as f32 + e.dims.height.as_nm() as f32 * 0.5)/1e6-1800.,
        ]).unwrap_or_default();
    let mut focus = std::mem::take(&mut vp.focus_requested);
    // ==================== AUTODESK SPATIAL KEYBOARD SHORTCUTS ====================
    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
    let f4_held = ui.input(|i| i.key_down(egui::Key::F4));
    let f2_held = ui.input(|i| i.key_down(egui::Key::F2));

    if !ui.ctx().wants_keyboard_input() {
        if response.hovered() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && active_command_label.is_some() && vp.rectangle_centered.is_none() {
            action = ViewportAction::ConfirmActiveCommand;
        }
        focus |= ui.input(|i| !i.modifiers.command && i.key_pressed(egui::Key::F));
        if ui.input(|i| i.key_pressed(egui::Key::F6)) {
            vp.reset_home();
        }
        if ui.input(|i| i.key_pressed(egui::Key::E)) {
            action = ViewportAction::StartExtrudeCommand;
        }
        if ui.input(|i| i.key_pressed(egui::Key::R) && !i.modifiers.command) {
            action = ViewportAction::StartSketchCommand;
        }
        if ui.input(|i| i.key_pressed(egui::Key::L) && !i.modifiers.command) {
            action = ViewportAction::StartLine;
        }
        if ui.input(|i| i.key_pressed(egui::Key::I)) {
            action = ViewportAction::InspectQto;
        }
        if ui.input(|i| i.key_pressed(egui::Key::M)) {
            if let Some(id) = selected_id {
                action = ViewportAction::EditEntityProperties(id);
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::D)) && active_command_label.is_some() {
            if let Some(p) = pointer_pos {
                if rect.contains(p) {
                    vp.confirm_corner_override = Some(p);
                }
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            vp.context_menu_entity = None;
            vp.confirm_corner_override = None;
            vp.marquee = None;
            if active_command_label.is_some() {
                action = ViewportAction::CancelActiveCommand;
            }
        }
    }

    // ==================== AUTODESK SPATIAL MOUSE LOGIC ====================
    if let Some(pos) = response.hover_pos() {
        vp.cursor_mm = (
            ((pos.x - rect.left()) * 20.0) as i64,
            ((pos.y - rect.top()) * 16.0) as i64,
        );
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        if scroll.abs() > 0.1 && vp.mode != ViewportMode::Drawing2D {
            let factor = (scroll * 0.0025).clamp(-0.7,0.7).exp();
            if vp.mode == ViewportMode::Single3D { vp.zoom_at(pos-rect.center(),factor); }
            else { vp.zoom = (vp.zoom*factor).clamp(0.0001,5.); }
        }
    }

    if response.middle_clicked() && vp.mode != ViewportMode::Drawing2D {
        let now = ui.input(|i| i.time);
        if now - vp.last_middle_click_time < 0.35 {
            vp.fit_next=true;
            vp.mode=ViewportMode::Single3D;
        }
        vp.last_middle_click_time = now;
    }

    let shift = ui.input(|i| i.modifiers.shift);
    let alt = ui.input(|i| i.modifiers.alt);
    if response.dragged() && vp.mode != ViewportMode::Drawing2D {
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Middle) {
            if shift {
                vp.orbit(delta,pivot);
            } else {
                vp.pan += delta;
            }
        } else if response.dragged_by(egui::PointerButton::Primary) {
            if f4_held || alt {
                vp.orbit(delta,pivot);
            } else if f2_held {
                vp.pan += delta;
            } else if let Some(cur_pos) = response.interact_pointer_pos().filter(|_|vp.rectangle_centered.is_none()) {
                match vp.marquee {
                    Some((start, _)) => vp.marquee = Some((start, cur_pos)),
                    None => vp.marquee = Some((cur_pos - delta, cur_pos)),
                }
            }
        } else if response.dragged_by(egui::PointerButton::Secondary) && shift {
            vp.orbit(delta,pivot);
        }
    }

    let valid_section=vp.section_z_mm.is_finite() && vp.section_angle.is_finite() && vp.section_axis<3;
    let section_z = if vp.section_view_enabled && valid_section {
        Some(section::Plane{axis:vp.section_axis,angle:vp.section_angle,depth:vp.section_z_mm})
    } else {
        None
    };

    let mut hitboxes: Vec<(Uuid, Rect, f32)> = Vec::new();

    // ==================== RENDER GRAPHICS AREA ====================
    match vp.mode {
        ViewportMode::Drawing2D => return ViewportAction::OpenSheet,
        ViewportMode::QuadView3D => {
            paint_scene_background(&painter, rect, vp.scene_bg);
            let mx = rect.center().x;
            let my = rect.center().y + 14.0;
            let quads = [
                (Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 36.0), Pos2::new(mx, my)), "俯视图 (Top)", 0.0_f32, std::f32::consts::FRAC_PI_2),
                (Rect::from_min_max(Pos2::new(mx, rect.top() + 36.0), Pos2::new(rect.right(), my)), "等轴测 (Isometric)", vp.yaw, vp.pitch),
                (Rect::from_min_max(Pos2::new(rect.left(), my), Pos2::new(mx, rect.bottom())), "前视图 (Front)", 0.0_f32, 0.0_f32),
                (Rect::from_min_max(Pos2::new(mx, my), Pos2::new(rect.right(), rect.bottom())), "右视图 (Right)", -std::f32::consts::FRAC_PI_2, 0.0_f32),
            ];
            for (qrect, qtitle, qy, qp) in quads {
                let qp_clip = painter.with_clip_rect(qrect);
                let hb = render_3d_scene_in_rect(
                    &qp_clip,
                    qrect,
                    qy,
                    qp,
                    vp.zoom * 0.60,
                    Vec2::ZERO,
                    vp.display_style,
                    vp.show_grid,
                    vp.show_origin,
                    vp.highlight_drafts, vp.changes.as_ref(),
                    section_z,
                    vp.exploded_view,
                    vp.show_fea_mesh,
                    vp.show_ref_planes,
                    entities,
                    hidden_ids,
                    transparent_ids,
                    rollback_limit,
                    selected_id,
                    active_day,
                    sim_result,
                    ghost_preview,
                );
                hitboxes.extend(hb);
                painter.rect_stroke(qrect, Rounding::ZERO, Stroke::new(1.0_f32, SW_BORDER));
                painter.text(
                    Pos2::new(qrect.left() + 8.0, qrect.top() + 6.0),
                    Align2::LEFT_TOP,
                    qtitle,
                    FontId::proportional(10.5),
                    SW_BLUE,
                );
            }
        }
        ViewportMode::Single3D => {
            paint_scene_background(&painter, rect, vp.scene_bg);
            hitboxes = render_3d_scene_in_rect(
                &painter,
                rect,
                vp.yaw,
                vp.pitch,
                vp.zoom,
                vp.pan,
                vp.display_style,
                vp.show_grid,
                vp.show_origin,
                vp.highlight_drafts, vp.changes.as_ref(),
                section_z,
                vp.exploded_view,
                vp.show_fea_mesh,
                vp.show_ref_planes,
                entities,
                hidden_ids,
                transparent_ids,
                rollback_limit,
                selected_id,
                active_day,
                sim_result,
                ghost_preview,
            );
        }
    }

    if vp.section_view_enabled&&!valid_section{
        painter.text(rect.center(),Align2::CENTER_TOP,crate::localize::tr(ui.ctx(),"无效剖切设置 · 已停止剖切显示"),FontId::proportional(14.),SW_ERR);
    }
    if vp.mode == ViewportMode::Single3D {
        for sketch in sketches.iter().filter(|s| !s.closed || matches!(s.plane.as_str(),"XZ"|"YZ")) {
            let project=|p:eng_core::sketch::SketchPoint2D|sketch.world_point(p).map(|q|{let [x,y,z]=q.map(|v|v.as_nm()as f32/1e6);rect.center()+vp.pan+vp.project_offset([x-8000.,y-5000.,z-1800.])});
            for i in 0..if sketch.closed{sketch.points.len()}else{sketch.points.len().saturating_sub(1)}{if let(Some(a),Some(b))=(project(sketch.points[i]),project(sketch.points[(i+1)%sketch.points.len()])){painter.line_segment([a,b],Stroke::new(2.0_f32,SW_BLUE));}}
        }
    }
    // Actual construction action waypoints projected with the same camera as
    // model entities. These are translation-origin paths, not swept volumes.
    if vp.mode==ViewportMode::Single3D {
        let project=|p:&eng_core::FixedPoint3D|rect.center()+vp.pan+vp.project_offset([p.x.as_nm() as f32/1e6-8000.,p.y.as_nm() as f32/1e6-5000.,p.z.as_nm() as f32/1e6-1800.]);
        for path in &vp.motion_paths{
            for pair in path.windows(2){painter.line_segment([project(&pair[0]),project(&pair[1])],Stroke::new(2.5_f32,Color32::from_rgb(240,150,22)));}
            for (i,p) in path.iter().enumerate(){let pos=project(p);painter.circle_filled(pos,4.,Color32::from_rgb(240,150,22));if i==0||i+1==path.len(){painter.text(pos+Vec2::new(6.,-8.),Align2::LEFT_BOTTOM,crate::localize::tr(ui.ctx(),if i==0{"起点"}else{"终点"}),FontId::proportional(11.),Color32::from_rgb(140,90,20));}}
        }
        for p in &vp.motion_markers{let pos=project(p);painter.circle_stroke(pos,13.,Stroke::new(3_f32,SW_ERR));painter.line_segment([pos-Vec2::new(8.,8.),pos+Vec2::new(8.,8.)],Stroke::new(2_f32,SW_ERR));painter.line_segment([pos-Vec2::new(8.,-8.),pos+Vec2::new(8.,-8.)],Stroke::new(2_f32,SW_ERR));}
    }
    if vp.mode==ViewportMode::Single3D && (vp.fit_next || focus) {
        let mut bounds=hitboxes.iter().filter(|(id,_,_)| !focus || selected_id.is_none() || Some(*id)==selected_id)
            .fold(Rect::NOTHING,|acc,(_,r,_)|acc.union(*r));
        if !focus{for p in vp.motion_paths.iter().flatten().chain(vp.motion_fit_points.iter()){let pos=rect.center()+vp.pan+vp.project_offset([p.x.as_nm() as f32/1e6-8000.,p.y.as_nm() as f32/1e6-5000.,p.z.as_nm() as f32/1e6-1800.]);bounds=bounds.union(Rect::from_center_size(pos,Vec2::splat(10.)));}}
        vp.fit(rect,bounds);
        ui.ctx().request_repaint();
    }

    // Autodesk Window (Blue L->R) vs Crossing (Green R->L) Selection Box
    if let Some((start, end)) = vp.marquee {
        let sel_rect = Rect::from_two_pos(start, end);
        let is_crossing = end.x < start.x;
        let fill = if is_crossing {
            Color32::from_rgba_unmultiplied(34, 197, 94, 42)
        } else {
            Color32::from_rgba_unmultiplied(0, 102, 204, 38)
        };
        let stroke = Stroke::new(
            1.2_f32,
            if is_crossing {
                Color32::from_rgb(22, 163, 74)
            } else {
                SW_BLUE
            },
        );
        painter.rect(sel_rect, Rounding::ZERO, fill, stroke);

        if response.drag_stopped() {
            hitboxes.sort_by(|a, b| a.2.total_cmp(&b.2));
            let matched = hitboxes.iter().find(|(_, r, _)| {
                if is_crossing {
                    sel_rect.intersects(*r)
                } else {
                    sel_rect.contains_rect(*r)
                }
            });
            if let Some((id, _, _)) = matched {
                action = ViewportAction::SelectEntity(*id);
            }
            vp.marquee = None;
        }
    }

    // 4. Bottom-Left Authentic SOLIDWORKS Reference Triad + Autodesk Spatial Legend
    if vp.mode != ViewportMode::Drawing2D {
        let cos_y = vp.yaw.cos();
        let sin_y = vp.yaw.sin();
        let cos_p = vp.pitch.cos();
        let sin_p = vp.pitch.sin();
        let origin = Pos2::new(rect.left() + 42.0, rect.bottom() - 40.0);
        let t_len = 26.0;
        let axes = [
            ("X", (1.0_f32, 0.0_f32, 0.0_f32), Color32::from_rgb(212, 48, 48)),
            ("Y", (0.0_f32, 1.0_f32, 0.0_f32), Color32::from_rgb(38, 156, 78)),
            ("Z", (0.0_f32, 0.0_f32, 1.0_f32), Color32::from_rgb(0, 102, 204)),
        ];
        for (name, (ax, ay, az), col) in axes {
            let rx = ax * cos_y - ay * sin_y;
            let ry = ax * sin_y + ay * cos_y;
            let rz = az * cos_p + ry * sin_p;
            let end = Pos2::new(origin.x + rx * t_len, origin.y - rz * t_len);
            painter.line_segment([origin, end], Stroke::new(1.8_f32, col));
            painter.text(
                Pos2::new(end.x + rx * 7.5, end.y - rz * 7.5),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(10.5),
                col,
            );
        }

        let hint=crate::localize::tr(ui.ctx(),"中键平移 · Shift+中键旋转 · F 聚焦 · 双击中键全图 · F6 等轴测");
        let hint_g = painter.layout_no_wrap(hint.to_string(), FontId::proportional(9.5), Color32::from_rgb(90, 102, 118));
        painter.galley(
            Pos2::new(rect.right() - hint_g.size().x - 10.0, rect.bottom() - 18.0),
            hint_g,
            Color32::BLACK,
        );
    }

    // 5. Compute Heads-Up View Toolbar rect first so Breadcrumbs never overlap it when Task Pane is open
    let hud_w = if vp.section_view_enabled { 362.0_f32 } else { 290.0_f32 };
    let hud_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + 20.0),
        Vec2::new(hud_w.min(rect.width() - 180.0), 28.0),
    );

    // 5A. Top-Left Authentic SOLIDWORKS Selection Breadcrumbs (Icon + Hierarchy Chain)
    if let Some(sel) = selected_id.and_then(|id| entities.iter().find(|e| e.id == id)) {
        let max_bc_w = (hud_rect.left() - rect.left() - 16.0).min(360.0);
        if max_bc_w > 120.0 {
            let tag_summary = if sel.property_overrides.get("assembly.scene_occurrence").is_some_and(|v|v=="true"){crate::localize::tr(ui.ctx(),"独立实例").to_string()}else{match &sel.classification {
                TagClassification::Classified { pbs, cbs } => {
                    format!("{} | {}", pbs.uniclass_code, cbs.cbs_code)
                }
                TagClassification::Draft => "DRAFT".to_string(),
            }};
            let bc_rect = Rect::from_min_size(
                Pos2::new(rect.left() + 8.0, rect.top() + 8.0),
                Vec2::new(max_bc_w, 22.0),
            );
            painter.rect(
                bc_rect,
                Rounding::same(2.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 210),
                Stroke::new(0.8_f32, Color32::from_rgb(200, 208, 218)),
            );
            let mut bc_ui = ui.new_child(egui::UiBuilder::new().max_rect(bc_rect.shrink2(Vec2::new(5.0, 2.0))));
            bc_ui.horizontal_centered(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                paint_icon(ui.painter(), ir, SwIcon::TreePart);
                let full_bc = format!("{} › {} ({})", project_code, sel.name, tag_summary);
                let max_ch = ((max_bc_w - 28.0) / 6.2).max(12.0) as usize;
                let shown = if full_bc.chars().count() > max_ch {
                    format!("{}…", full_bc.chars().take(max_ch.saturating_sub(1)).collect::<String>())
                } else {
                    full_bc
                };
                ui.label(
                    egui::RichText::new(shown)
                        .size(10.0)
                        .color(Color32::from_rgb(40, 48, 58)),
                );
            });
        }
    }

    // 5B. Official SOLIDWORKS Flyout FeatureManager Design Tree (when PropertyManager is open)
    if property_manager_open && vp.mode != ViewportMode::Drawing2D {
        let fly_h = if vp.flyout_tree_expanded { 190.0 } else { 22.0 };
        let fly_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 8.0, rect.top() + 34.0),
            Vec2::new(195.0, fly_h),
        );
        painter.rect(
            fly_rect,
            Rounding::same(2.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, 215),
            Stroke::new(1.0_f32, SW_BORDER),
        );
        let mut fly_ui = ui.new_child(egui::UiBuilder::new().max_rect(fly_rect.shrink(4.0)));
        fly_ui.vertical(|ui| {
            let hdr = if vp.flyout_tree_expanded {
                format!("▼ {project_code} 特征树")
            } else {
                format!("▶ {project_code} 特征树")
            };
            if ui.selectable_label(false, egui::RichText::new(crate::localize::tr_message(ui.ctx(),hdr)).strong().size(10.5).color(SW_BLUE)).clicked() {
                vp.flyout_tree_expanded = !vp.flyout_tree_expanded;
            }
            if vp.flyout_tree_expanded {
                egui::ScrollArea::vertical().id_salt("flyout_fm_scroll").show(ui, |ui| {
                    for e in entities.iter().take(rollback_limit) {
                        let is_sel = selected_id == Some(e.id);
                        if ui.selectable_label(is_sel, egui::RichText::new(&e.name).size(10.0)).clicked() {
                            action = ViewportAction::SelectEntity(e.id);
                        }
                    }
                });
            }
        });
    }

    // 6. AUTHENTIC SOLIDWORKS ICON-ONLY TRANSLUCENT HEADS-UP VIEW TOOLBAR (Top Center)
    painter.rect(
        hud_rect,
        Rounding::same(3.0),
        Color32::from_rgba_unmultiplied(245, 247, 250, 224),
        Stroke::new(0.9_f32, Color32::from_rgb(198, 206, 216)),
    );
    let mut hud_ui = ui.new_child(egui::UiBuilder::new().max_rect(hud_rect.shrink2(Vec2::new(5.0, 2.0))));
    hud_ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if sw_icon_btn(ui, SwIcon::ZoomFit, 16.0, false, "整屏显示全图 / Home (F6 / 双击中键)").clicked() {
            vp.mode = ViewportMode::Single3D;
            vp.reset_home();
        }
        if sw_icon_btn(ui, SwIcon::SectionCut, 16.0, vp.section_view_enabled, "剖面视图 (Section View)").clicked() {
            vp.section_view_enabled = !vp.section_view_enabled;
        }
        if vp.section_view_enabled {
            ui.menu_button(crate::localize::tr(ui.ctx(),"剖切设置"),|ui|vp.section_settings(ui));
        }
        // View Orientation popup menu (authentic SW icon + dropdown)
        ui.menu_button(crate::localize::tr(ui.ctx(),"视图▼"), |ui| {
            if ui.button(crate::localize::tr(ui.ctx(),"等轴测 (Isometric / F6)")).clicked() { vp.mode = ViewportMode::Single3D; vp.reset_home(); ui.close_menu(); }
            if ui.button(crate::localize::tr(ui.ctx(),"俯视图 (Top)")).clicked() { vp.orient([0,0,1]); ui.close_menu(); }
            if ui.button(crate::localize::tr(ui.ctx(),"前视图 (Front)")).clicked() { vp.orient([0,-1,0]); ui.close_menu(); }
            if ui.button(crate::localize::tr(ui.ctx(),"右视图 (Right)")).clicked() { vp.orient([1,0,0]); ui.close_menu(); }
        });
        if sw_icon_btn(ui, SwIcon::QuadViews, 16.0, vp.mode == ViewportMode::QuadView3D, "四视图分屏 (Quad Viewports)").clicked() {
            vp.mode = if vp.mode == ViewportMode::QuadView3D {
                ViewportMode::Single3D
            } else {
                ViewportMode::QuadView3D
            };
        }
        if sw_icon_btn(
            ui,
            if vp.display_style == DisplayStyle::ShadedWithEdges { SwIcon::DisplayShaded } else { SwIcon::DisplayWireframe },
            16.0,
            vp.display_style == DisplayStyle::Wireframe,
            "显示样式: 带边线上色 / 线框",
        ).clicked() {
            vp.display_style = match vp.display_style {
                DisplayStyle::ShadedWithEdges => DisplayStyle::Wireframe,
                DisplayStyle::Wireframe => DisplayStyle::ShadedWithEdges,
            };
        }
        if sw_icon_btn(
            ui,
            if vp.show_origin { SwIcon::EyeVisible } else { SwIcon::EyeHidden },
            16.0,
            vp.show_grid,
            "隐藏/显示 网格与原点",
        ).clicked() {
            vp.show_grid = !vp.show_grid;
        }
        if sw_icon_btn(ui, SwIcon::BeachBallAppearance, 16.0, false, "编辑外观与布景 (Edit Appearance)").clicked() {
            action = ViewportAction::OpenAppearancesPane;
        }
        if sw_icon_btn(ui, SwIcon::SceneMonitor, 16.0, false, "切换布景亮度 (3 Point Faded / 纯白 / 深灰)").clicked() {
            vp.scene_bg = match vp.scene_bg {
                SceneBackground::ClassicBlue => SceneBackground::PlainWhite,
                SceneBackground::PlainWhite => SceneBackground::StudioDark,
                SceneBackground::StudioDark => SceneBackground::ClassicBlue,
            };
        }
        if sw_icon_btn(ui, SwIcon::DrawingSheet, 16.0, vp.mode == ViewportMode::Drawing2D, "切换 2D 工程图图纸视图").clicked() {
            action = ViewportAction::OpenSheet;
        }
    });

    let cube_rect=navigation::cube(ui,rect,vp,pivot);
    let top_right_rect = if let Some(cmd_lbl) = active_command_label {
        let cc_pos = vp
            .confirm_corner_override
            .unwrap_or_else(|| Pos2::new(rect.right() - 118.0, if cube_rect.is_positive(){cube_rect.bottom()+4.}else{rect.top()+8.}));
        let r = Rect::from_min_size(cc_pos, Vec2::new(110.0, 46.0));
        painter.rect(
            r,
            Rounding::same(3.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, 240),
            Stroke::new(1.1_f32, SW_BLUE),
        );
        let mut cc_ui = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(4.0)));
        cc_ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(crate::localize::tr(ui.ctx(),cmd_lbl)).size(10.0).strong().color(SW_BLUE));
            ui.horizontal(|ui| {
                if sw_icon_btn(ui, SwIcon::CheckOk, 15.0, false, "确认 (按 D 移至鼠标)").clicked() {
                    vp.confirm_corner_override = None;
                    action = ViewportAction::ConfirmActiveCommand;
                }
                if sw_icon_btn(ui, SwIcon::ClearX, 15.0, false, "取消 (Esc)").clicked() {
                    vp.confirm_corner_override = None;
                    action = ViewportAction::CancelActiveCommand;
                }
            });
        });
        r
    } else {
        Rect::NOTHING
    };

    // 8. Right-Click Entity Context Menu
    if let Some((ctx_id, c_pos)) = vp.context_menu_entity {
        let c_rect = Rect::from_min_size(
            Pos2::new(
                c_pos.x.clamp(rect.left() + 8.0, rect.right() - 180.0),
                c_pos.y.clamp(rect.top() + 8.0, rect.bottom() - 125.0),
            ),
            Vec2::new(172.0, 118.0),
        );
        painter.rect(
            c_rect,
            Rounding::same(2.0),
            Color32::WHITE,
            Stroke::new(1.0_f32, SW_BORDER),
        );
        let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(c_rect.shrink(5.0)));
        c_ui.vertical(|ui| {
            ui.label(egui::RichText::new(crate::localize::tr(ui.ctx(),"快捷操作菜单")).strong().size(10.5).color(SW_BLUE));
            if ui.selectable_label(false, crate::localize::tr(ui.ctx(),"编辑属性 / 方程式 (M)")).clicked() {
                vp.context_menu_entity = None;
                action = ViewportAction::EditEntityProperties(ctx_id);
            }
            if ui.selectable_label(false, crate::localize::tr(ui.ctx(),"成对赋码 PBS+CBS")).clicked() {
                vp.context_menu_entity = None;
                action = ViewportAction::AssignTags(ctx_id);
            }
            if ui.selectable_label(false, crate::localize::tr(ui.ctx(),"运行物理静力仿真")).clicked() {
                vp.context_menu_entity = None;
                action = ViewportAction::RunStructuralSim(ctx_id);
            }
            if ui.selectable_label(false, crate::localize::tr(ui.ctx(),"运行帕累托寻优")).clicked() {
                vp.context_menu_entity = None;
                action = ViewportAction::RunPareto(ctx_id);
            }
        });
    }

    if vp.rectangle_centered.is_some() && vp.mode==ViewportMode::Single3D {
        if let Some(p) = response.hover_pos().filter(|p| !cube_rect.contains(*p) && !hud_rect.contains(*p) && !top_right_rect.contains(*p)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let line=vp.line;
            if let Some(bounds)=vp.rectangle_input(p,rect,response.clicked(),&painter) {
                return if line {ViewportAction::SketchLine(bounds)} else {ViewportAction::SketchBounds(bounds)};
            }
        }
    }
    // Left-click pick & Right-click context menu
    if vp.mode != ViewportMode::Drawing2D && response.clicked() {
        if let Some(click_pos) = response.interact_pointer_pos() {
            if !hud_rect.contains(click_pos) && !top_right_rect.contains(click_pos) && !cube_rect.contains(click_pos) && vp.rectangle_centered.is_none() {
                vp.context_menu_entity = None;
                hitboxes.sort_by(|a, b| a.2.total_cmp(&b.2));
                if let Some((id, _, _)) = hitboxes.iter().find(|(_, r, _)| r.contains(click_pos)) {
                    action = if response.double_clicked(){ViewportAction::EditEntityProperties(*id)}else{ViewportAction::SelectEntity(*id)};
                }
            }
        }
    }
    if vp.mode != ViewportMode::Drawing2D && response.secondary_clicked() {
        if let Some(click_pos) = response.interact_pointer_pos().filter(|p|!cube_rect.contains(*p)) {
            hitboxes.sort_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((id, _, _)) = hitboxes.iter().find(|(_, r, _)| r.contains(click_pos)) {
                vp.context_menu_entity = Some((*id, click_pos));
                action = ViewportAction::SelectEntity(*id);
            } else {
                vp.context_menu_entity = None;
            }
        }
    }

    action
}

#[test]
fn empty_model_layer_draws_no_geometry_or_shadow() {
    let vp = ViewportState::default();
    let ctx = egui::Context::default();
    let out = ctx.run(Default::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let hits = render_3d_scene_in_rect(
            &painter, Rect::from_min_size(Pos2::ZERO, Vec2::new(1024., 680.)),
            vp.yaw, vp.pitch, vp.zoom, vp.pan, vp.display_style, vp.show_grid,
            vp.show_origin, vp.highlight_drafts, None, None, vp.exploded_view,
            vp.show_fea_mesh, vp.show_ref_planes, &[], &HashSet::new(),
            &HashSet::new(), 0, None, None, None, None,
        );
        assert!(hits.is_empty());
    });
    assert!(out.shapes.is_empty());
}

#[test]
fn r13_invalid_camera_section_and_ghost_are_finite_and_visible(){
    let ctx=egui::Context::default();let mut vp=ViewportState::default();vp.yaw=f32::NAN;vp.zoom=f32::INFINITY;vp.pan.x=f32::NAN;vp.section_view_enabled=true;vp.section_axis=9;vp.section_z_mm=f32::INFINITY;
    let o=ctx.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(900.,700.))),..Default::default()},|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            show_viewport(ui,&mut vp,"R13",&[],&[],&HashSet::new(),&HashSet::new(),0,None,None,None,None,Some(GhostPreviewBox{x_mm:0.,y_mm:0.,z_mm:0.,l_mm:f32::NAN,w_mm:f32::INFINITY,h_mm:1.}),false);
        });
    });
    let text=o.shapes.iter().filter_map(|s|match &s.shape{Shape::Text(t)=>Some(t.galley.text()),_=>None}).collect::<Vec<_>>();
    assert!(text.iter().any(|s|s.contains("无效预览尺寸")));assert!(text.iter().any(|s|s.contains("无效剖切设置")));
    assert!([vp.yaw,vp.pitch,vp.zoom,vp.pan.x,vp.pan.y].iter().all(|v|v.is_finite()));
    assert!(ctx.tessellate(o.shapes,o.pixels_per_point).iter().all(|m|match &m.primitive{egui::epaint::Primitive::Mesh(v)=>v.vertices.iter().all(|v|v.pos.x.is_finite()&&v.pos.y.is_finite()),_=>true}));
}
