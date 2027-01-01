//! Custom Procedural Vector CAD Icon Painter (Authentic SOLIDWORKS 2025/2026 Industrial Palette).
//! Zero external copyrighted artwork — 100% procedural vector shapes rendered crisply at any DPI.

use egui::{Color32, Pos2, Rect, Rounding, Sense, Shape, Stroke, Ui, Vec2};

pub const ICON_BLUE: Color32 = Color32::from_rgb(24, 110, 205);
pub const ICON_BLUE_LIGHT: Color32 = Color32::from_rgb(132, 189, 245);
pub const ICON_BLUE_DARK: Color32 = Color32::from_rgb(18, 72, 138);
pub const ICON_AMBER: Color32 = Color32::from_rgb(230, 175, 46);
pub const ICON_AMBER_LIGHT: Color32 = Color32::from_rgb(252, 224, 130);
pub const ICON_GREEN: Color32 = Color32::from_rgb(38, 156, 78);
pub const ICON_RED: Color32 = Color32::from_rgb(212, 48, 48);
pub const ICON_PURPLE: Color32 = Color32::from_rgb(126, 62, 196);
pub const ICON_GREY: Color32 = Color32::from_rgb(90, 102, 118);
pub const ICON_GREY_LIGHT: Color32 = Color32::from_rgb(206, 214, 224);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwIcon {
    Undo, Redo, Previous, Skip, Complete, Reopen, Language, Units, Grid, Snap, Ortho, Polar, CenterRect, RoundPattern, SplitBody, MergeBody, SubtractBody, IntersectBody, Trash, ZoomIn, ZoomOut, Move, Copy, Lock, Play, Chain, ExtendLine, SplitLine, Pause, StepForward, First, Last, Up, Down, StandardRics, StandardCn, StandardCsi, StaticClash, DynamicScan,
    // Standard Toolbar
    WelcomeHome,
    NewDoc,
    OpenFolder,
    SaveDisk,
    RebuildTrafficLight,
    Print,
    SearchGlass,
    // Sketch CommandManager (SOLIDWORKS Sketch Tab)
    SketchRect,
    SmartDimension,
    SketchLine,
    SketchCircle,
    SketchArc,
    SketchPolygon,
    SketchFillet,
    SketchTrim,
    SketchConvert,
    SketchOffset,
    SketchMirror,
    SketchRotate,
    SketchPattern,
    SketchRelations,
    SketchSlot,
    SketchSpline,
    SketchText,
    // Features CommandManager (SOLIDWORKS Features Tab)
    ExtrudeBoss,
    RevolveBoss,
    SweepBoss,
    LoftBoss,
    ExtrudeCut,
    HoleWizard,
    FeatureFillet,
    FeatureChamfer,
    FeatureRib,
    FeatureDraft,
    LinearPattern,
    GridSolidPattern,
    MirrorFeature,
    ShellHollow,
    RefPlane,
    CurveHelix,
    Equations,
    // Drawing CommandManager (SOLIDWORKS Drawing & Annotation Tab)
    DrawingSheet,
    ProjectedView,
    DetailCircleView,
    NoteAnnotation,
    LinkedLeader,
    TechDrawKernel,
    GlobalSketchSolver,
    PartKernelSolid,
    BalloonCallout,
    CenterlineMark,
    GdtTolerance,
    DatumFeature,
    // Props / Governance
    DualTags,
    RuleBolt,
    IndustryCatalog,
    // Simulation CommandManager (SOLIDWORKS Simulation Tab)
    SimFixture,
    SimLoad,
    SimMesh,
    ProbeSensor,
    FeaStress,
    FeaThermal,
    FeaChem,
    FeaEmc,
    // Assembly CommandManager (SOLIDWORKS Assembly Tab)
    InsertComponent,
    AssemblyMates,
    ExplodedView,
    ClearanceCheck,
    // Motion / QTO / Costing / AI / Phase4
    Motion4D,
    MotorActuator,
    SpringDamper,
    KeyframeDiamond,
    QtoMeasure,
    MassScale,
    CarbonLeaf,
    CostingBoq,
    CurrencyFx,
    AiSparkCube,
    DxfConvert,
    ExportArrow,
    ParetoChart,
    VoDiff,
    BenchmarkGauge,
    ClearX,
    CheckOk,
    // Manager Pane Tabs & FeatureManager Tree
    TabFeatureTree,
    TabPropertyMgr,
    TabConfigCbs,
    TabDisplayMgr,
    TreeAssembly,
    TreeFolder,
    TreePlane,
    TreeOrigin,
    TreePart,
    TreeMaterial,
    // Display Pane & Heads-Up View Toolbar
    EyeVisible,
    EyeHidden,
    ZoomFit,
    SectionCut,
    ViewCubeIcon,
    DisplayShaded,
    DisplayWireframe,
    QuadViews,
    BeachBallAppearance,
    SceneMonitor,
    DesignLibraryBooks,
    ViewPaletteIcon,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: SwIcon) {
    let w = rect.width();
    let h = rect.height();
    let x = |fx: f32| rect.left() + w * fx;
    let y = |fy: f32| rect.top() + h * fy;
    let p = |fx: f32, fy: f32| Pos2::new(x(fx), y(fy));
    let s1 = Stroke::new((w * 0.055).clamp(1.0, 1.5), ICON_GREY);
    let sb = Stroke::new((w * 0.065).clamp(1.0, 1.7), ICON_BLUE_DARK);
    let sblue = Stroke::new((w * 0.070).clamp(1.2, 1.8), ICON_BLUE);

    match icon {
        SwIcon::Undo|SwIcon::Redo|SwIcon::Reopen => {
            let flip=icon==SwIcon::Redo;
            let q=|a:f32,b:f32|p(if flip{1.-a}else{a},b);
            painter.add(Shape::line(vec![q(0.18,0.42),q(0.36,0.42),q(0.65,0.42),q(0.79,0.55),q(0.76,0.72),q(0.59,0.80),q(0.34,0.80)],sblue));
            painter.add(Shape::line(vec![q(0.43,0.16),q(0.18,0.42),q(0.43,0.66)],sblue));
            if icon==SwIcon::Reopen{painter.circle_filled(p(0.79,0.23),w*0.10,ICON_AMBER);}
        }
        SwIcon::Previous|SwIcon::Skip|SwIcon::Complete => {
            let left=icon==SwIcon::Previous;
            let q=|a:f32,b:f32|p(if left{1.-a}else{a},b);
            let col=if icon==SwIcon::Complete{ICON_GREEN}else{ICON_BLUE};
            painter.line_segment([q(0.12,0.50),q(0.79,0.50)],Stroke::new(1.7_f32,col));
            painter.add(Shape::line(vec![q(0.54,0.25),q(0.81,0.50),q(0.54,0.75)],Stroke::new(1.7_f32,col)));
            if icon==SwIcon::Skip{painter.line_segment([p(0.91,0.21),p(0.91,0.79)],s1);}
            if icon==SwIcon::Complete{painter.add(Shape::line(vec![p(0.13,0.18),p(0.23,0.29),p(0.42,0.10)],Stroke::new(1.4_f32,col)));}
        }
        SwIcon::Language => {
            painter.circle_stroke(p(0.50,0.50),w*0.38,sblue);
            painter.add(Shape::line(vec![p(0.50,0.12),p(0.32,0.30),p(0.28,0.50),p(0.32,0.70),p(0.50,0.88)],s1));
            painter.add(Shape::line(vec![p(0.50,0.12),p(0.68,0.30),p(0.72,0.50),p(0.68,0.70),p(0.50,0.88)],s1));
            painter.line_segment([p(0.12,0.50),p(0.88,0.50)],s1);
        }
        SwIcon::Units => {
            painter.rect(Rect::from_min_max(p(0.08,0.30),p(0.92,0.70)),Rounding::same(1.),ICON_AMBER_LIGHT,sb);
            for i in 1..6{let f=0.1+i as f32*0.12;painter.line_segment([p(f,0.31),p(f,if i%2==0{0.56}else{0.46})],s1);}
        }
        SwIcon::Grid|SwIcon::Snap|SwIcon::Ortho|SwIcon::Polar|SwIcon::CenterRect => {
            match icon {
                SwIcon::Grid=>{for v in [0.2,0.5,0.8]{painter.line_segment([p(v,0.12),p(v,0.88)],s1);painter.line_segment([p(0.12,v),p(0.88,v)],s1);}}
                SwIcon::Snap=>{for a in [0.23,0.77]{for b in [0.23,0.77]{painter.circle_filled(p(a,b),w*0.04,ICON_GREY);}}painter.rect_stroke(Rect::from_center_size(p(0.50,0.50),Vec2::splat(w*0.32)),Rounding::ZERO,sblue);}
                SwIcon::Ortho=>{painter.add(Shape::line(vec![p(0.2,0.2),p(0.2,0.8),p(0.8,0.8)],sblue));painter.rect_stroke(Rect::from_min_max(p(0.2,0.61),p(0.39,0.8)),Rounding::ZERO,s1);}
                SwIcon::Polar=>{painter.add(Shape::line(vec![p(0.17,0.80),p(0.76,0.80)],s1));painter.line_segment([p(0.17,0.80),p(0.75,0.20)],sblue);painter.add(Shape::line(vec![p(0.44,0.80),p(0.42,0.66),p(0.35,0.56)],s1));}
                _=>{painter.rect_stroke(Rect::from_min_max(p(0.13,0.24),p(0.87,0.76)),Rounding::ZERO,sblue);painter.line_segment([p(0.40,0.5),p(0.60,0.5)],s1);painter.line_segment([p(0.5,0.40),p(0.5,0.60)],s1);}
            }
        }
        SwIcon::RoundPattern => {
            painter.circle_stroke(p(0.5,0.5),w*0.28,s1);
            for (a,b) in [(0.5,0.18),(0.82,0.5),(0.5,0.82),(0.18,0.5)]{painter.rect_filled(Rect::from_center_size(p(a,b),Vec2::splat(w*0.16)),Rounding::ZERO,ICON_BLUE);}
            painter.circle_filled(p(0.5,0.5),w*0.055,ICON_AMBER);
        }
        SwIcon::SplitBody|SwIcon::MergeBody => {
            for (a,b) in [(0.13,0.41),(0.59,0.87)]{painter.rect(Rect::from_min_max(p(a,0.24),p(b,0.76)),Rounding::ZERO,ICON_BLUE_LIGHT,sb);}
            if icon==SwIcon::SplitBody{painter.line_segment([p(0.5,0.09),p(0.5,0.91)],Stroke::new(1.6_f32,ICON_RED));}
            else{painter.line_segment([p(0.31,0.5),p(0.69,0.5)],Stroke::new(2.2_f32,ICON_GREEN));painter.circle_filled(p(0.5,0.5),w*0.10,ICON_GREEN);}
        }
        SwIcon::IntersectBody=>{
            painter.rect_stroke(Rect::from_min_max(p(0.10,0.12),p(0.66,0.68)),Rounding::ZERO,sblue);
            painter.rect_stroke(Rect::from_min_max(p(0.34,0.34),p(0.90,0.90)),Rounding::ZERO,Stroke::new(1.4_f32,ICON_AMBER));
            painter.rect(Rect::from_min_max(p(0.34,0.34),p(0.66,0.68)),Rounding::ZERO,ICON_GREEN,Stroke::new(1.3_f32,ICON_GREEN));
        }
        SwIcon::SubtractBody=>{
            // Blue retained stock, red hatched cutter; subtraction minus.
            painter.rect_filled(Rect::from_min_max(p(0.10,0.24),p(0.68,0.40)),Rounding::ZERO,ICON_BLUE_LIGHT);painter.rect_filled(Rect::from_min_max(p(0.10,0.40),p(0.40,0.72)),Rounding::ZERO,ICON_BLUE_LIGHT);painter.add(Shape::closed_line(vec![p(0.10,0.24),p(0.68,0.24),p(0.68,0.40),p(0.40,0.40),p(0.40,0.72),p(0.10,0.72)],sb));
            painter.rect_stroke(Rect::from_min_max(p(0.40,0.40),p(0.85,0.84)),Rounding::ZERO,Stroke::new(1.7_f32,ICON_RED));
            painter.line_segment([p(0.51,0.62),p(0.74,0.62)],Stroke::new(2_f32,ICON_RED));
        }
        SwIcon::Trash=>{
            painter.rect(Rect::from_min_max(p(0.26,0.31),p(0.74,0.88)),Rounding::same(1.),Color32::from_rgb(255,235,235),Stroke::new(1.4_f32,ICON_RED));
            painter.line_segment([p(0.17,0.25),p(0.83,0.25)],Stroke::new(1.6_f32,ICON_RED));
            painter.line_segment([p(0.39,0.14),p(0.61,0.14)],s1);
            for f in [0.42,0.58]{painter.line_segment([p(f,0.42),p(f,0.75)],s1);}
        }
        SwIcon::ZoomIn|SwIcon::ZoomOut=>{
            painter.circle_stroke(p(0.43,0.43),w*0.30,sblue);painter.line_segment([p(0.64,0.64),p(0.90,0.90)],sblue);
            painter.line_segment([p(0.25,0.43),p(0.61,0.43)],sblue);
            if icon==SwIcon::ZoomIn{painter.line_segment([p(0.43,0.25),p(0.43,0.61)],sblue);}
        }
        SwIcon::Move=>{
            for (a,b) in [(0.5,0.10),(0.5,0.90),(0.10,0.5),(0.90,0.5)]{painter.line_segment([p(0.5,0.5),p(a,b)],sblue);let dx=0.5-a;let dy=0.5-b;let head=p(a,b);painter.add(Shape::line(vec![p(a+dx*0.35-dy*0.2,b+dy*0.35+dx*0.2),head,p(a+dx*0.35+dy*0.2,b+dy*0.35-dx*0.2)],sblue));}
        }
        SwIcon::Copy=>{
            painter.rect(Rect::from_min_max(p(0.12,0.11),p(0.67,0.66)),Rounding::same(1.),Color32::WHITE,s1);
            painter.rect(Rect::from_min_max(p(0.33,0.34),p(0.88,0.89)),Rounding::same(1.),ICON_BLUE_LIGHT,sblue);
        }
        SwIcon::Lock=>{
            painter.circle_stroke(p(0.50,0.32),w*0.23,sb);
            painter.rect(Rect::from_min_max(p(0.20,0.38),p(0.80,0.88)),Rounding::same(2.),ICON_AMBER_LIGHT,sb);
            painter.circle_filled(p(0.5,0.60),w*0.062,ICON_GREY);
        }
        SwIcon::Play=>{painter.add(Shape::convex_polygon(vec![p(0.24,0.14),p(0.85,0.50),p(0.24,0.86)],ICON_GREEN,Stroke::new(1.4_f32,ICON_BLUE_DARK)));}
        SwIcon::Chain=>{
            painter.circle_stroke(p(0.35,0.35),w*0.22,sblue);painter.circle_stroke(p(0.65,0.65),w*0.22,sblue);painter.line_segment([p(0.38,0.38),p(0.62,0.62)],Stroke::new(2_f32,ICON_BLUE));
        }
        SwIcon::ExtendLine|SwIcon::SplitLine=>{
            painter.line_segment([p(0.12,0.80),p(0.63,0.29)],sblue);
            if icon==SwIcon::ExtendLine{painter.line_segment([p(0.69,0.23),p(0.78,0.14)],Stroke::new(1.2_f32,ICON_AMBER));painter.line_segment([p(0.83,0.09),p(0.92,0.0)],Stroke::new(1.2_f32,ICON_AMBER));}
            else{painter.circle_filled(p(0.40,0.52),w*0.08,ICON_RED);painter.line_segment([p(0.69,0.23),p(0.90,0.02)],sblue);}
        }
        SwIcon::Pause=>{
            for a in [0.25,0.58]{painter.rect_filled(Rect::from_min_max(p(a,0.18),p(a+0.17,0.82)),Rounding::same(1.),ICON_BLUE);}
        }
        SwIcon::StepForward|SwIcon::First|SwIcon::Last=>{
            let reverse=icon==SwIcon::First;let q=|a:f32,b:f32|p(if reverse{1.-a}else{a},b);
            painter.add(Shape::convex_polygon(vec![q(0.13,0.18),q(0.73,0.50),q(0.13,0.82)],ICON_BLUE_LIGHT,sblue));
            painter.line_segment([q(0.84,0.15),q(0.84,0.85)],sblue);
            if icon==SwIcon::StepForward{painter.circle_filled(p(0.10,0.10),w*0.055,ICON_AMBER);}
        }
        SwIcon::Up|SwIcon::Down=>{
            let b=|v:f32|if icon==SwIcon::Up{v}else{1.-v};
            painter.line_segment([p(0.5,b(0.82)),p(0.5,b(0.18))],sblue);
            painter.add(Shape::line(vec![p(0.2,b(0.48)),p(0.5,b(0.18)),p(0.8,b(0.48))],sblue));
        }
        SwIcon::StandardRics|SwIcon::StandardCn|SwIcon::StandardCsi=>{
            painter.rect(Rect::from_min_max(p(0.12,0.10),p(0.88,0.90)),Rounding::same(1.),Color32::WHITE,s1);
            let col=match icon{SwIcon::StandardRics=>ICON_BLUE,SwIcon::StandardCn=>ICON_RED,_=>ICON_GREEN};
            painter.rect_filled(Rect::from_min_max(p(0.12,0.10),p(0.88,0.27)),Rounding::ZERO,col);
            match icon{
                SwIcon::StandardRics=>for v in [0.42,0.59,0.76]{painter.line_segment([p(0.24,v),p(0.75,v)],sblue);},
                SwIcon::StandardCn=>for yv in [0.43,0.70]{for xv in [0.34,0.66]{painter.rect_stroke(Rect::from_center_size(p(xv,yv),Vec2::splat(w*0.20)),Rounding::ZERO,Stroke::new(1.0_f32,col));}},
                _=>for (xv,yv) in [(0.5,0.40),(0.32,0.64),(0.68,0.64)]{painter.rect_filled(Rect::from_center_size(p(xv,yv),Vec2::splat(w*0.22)),Rounding::ZERO,col);}
            }
        }
        SwIcon::StaticClash|SwIcon::DynamicScan=>{
            painter.rect(Rect::from_min_max(p(0.12,0.24),p(0.61,0.74)),Rounding::ZERO,ICON_BLUE_LIGHT,sb);
            painter.rect(Rect::from_min_max(p(0.39,0.37),p(0.86,0.87)),Rounding::ZERO,Color32::from_rgba_unmultiplied(212,48,48,100),Stroke::new(1.4_f32,ICON_RED));
            if icon==SwIcon::DynamicScan{
                painter.add(Shape::line(vec![p(0.09,0.12),p(0.52,0.12),p(0.81,0.12)],sblue));
                painter.add(Shape::line(vec![p(0.67,0.02),p(0.81,0.12),p(0.67,0.22)],sblue));
                for v in [0.22,0.43,0.64]{painter.circle_filled(p(v,0.12),w*0.055,ICON_AMBER);}
            }
        }
        // ===== STANDARD TOOLBAR =====
        SwIcon::WelcomeHome => {
            let roof = vec![p(0.12, 0.50), p(0.50, 0.14), p(0.88, 0.50)];
            painter.add(Shape::convex_polygon(roof, ICON_BLUE_LIGHT, sb));
            painter.rect(Rect::from_min_max(p(0.24, 0.48), p(0.76, 0.88)), Rounding::ZERO, Color32::WHITE, sb);
            painter.rect_filled(Rect::from_min_max(p(0.42, 0.62), p(0.58, 0.88)), Rounding::ZERO, ICON_AMBER);
        }
        SwIcon::NewDoc => {
            painter.rect(Rect::from_min_max(p(0.20, 0.12), p(0.80, 0.88)), Rounding::ZERO, Color32::WHITE, s1);
            painter.line_segment([p(0.60, 0.12), p(0.80, 0.30)], s1);
            painter.line_segment([p(0.32, 0.44), p(0.68, 0.44)], Stroke::new(1.0_f32, ICON_BLUE));
            painter.line_segment([p(0.32, 0.60), p(0.68, 0.60)], Stroke::new(1.0_f32, ICON_BLUE));
        }
        SwIcon::OpenFolder | SwIcon::TreeFolder => {
            painter.rect(Rect::from_min_max(p(0.10, 0.22), p(0.46, 0.38)), Rounding::same(1.0), ICON_AMBER, Stroke::new(1.0_f32, Color32::from_rgb(168, 120, 20)));
            painter.rect(Rect::from_min_max(p(0.10, 0.34), p(0.90, 0.82)), Rounding::same(1.0), ICON_AMBER_LIGHT, Stroke::new(1.0_f32, Color32::from_rgb(168, 120, 20)));
        }
        SwIcon::SaveDisk => {
            painter.rect(Rect::from_min_max(p(0.14, 0.14), p(0.86, 0.86)), Rounding::same(1.5), ICON_BLUE, sb);
            painter.rect_filled(Rect::from_min_max(p(0.28, 0.16), p(0.68, 0.42)), Rounding::ZERO, Color32::WHITE);
            painter.rect_filled(Rect::from_min_max(p(0.26, 0.54), p(0.74, 0.84)), Rounding::ZERO, Color32::from_rgb(240, 244, 250));
        }
        SwIcon::RebuildTrafficLight => {
            painter.rect(Rect::from_min_max(p(0.26, 0.08), p(0.74, 0.92)), Rounding::same(2.5), Color32::from_rgb(65, 75, 88), Stroke::new(1.0_f32, Color32::from_rgb(35, 42, 50)));
            let r = (w * 0.14).max(2.0);
            painter.circle_filled(p(0.50, 0.25), r, ICON_RED);
            painter.circle_filled(p(0.50, 0.50), r, ICON_AMBER);
            painter.circle_filled(p(0.50, 0.75), r, ICON_GREEN);
        }
        SwIcon::Print => {
            painter.rect(Rect::from_min_max(p(0.26, 0.14), p(0.74, 0.42)), Rounding::ZERO, Color32::WHITE, s1);
            painter.rect(Rect::from_min_max(p(0.14, 0.38), p(0.86, 0.72)), Rounding::same(1.5), ICON_GREY_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.28, 0.62), p(0.72, 0.88)), Rounding::ZERO, Color32::WHITE, s1);
        }
        SwIcon::SearchGlass => {
            painter.circle_stroke(p(0.44, 0.44), w * 0.26, Stroke::new(1.5_f32, ICON_BLUE));
            painter.line_segment([p(0.64, 0.64), p(0.88, 0.88)], Stroke::new(1.8_f32, ICON_BLUE_DARK));
        }

        // ===== SKETCH COMMANDMANAGER =====
        SwIcon::SketchRect => {
            let r = Rect::from_min_max(p(0.16, 0.24), p(0.76, 0.82));
            painter.rect(r, Rounding::ZERO, Color32::from_rgba_unmultiplied(132, 189, 245, 70), Stroke::new(1.4_f32, ICON_BLUE));
            for pt in [p(0.16, 0.24), p(0.76, 0.24), p(0.76, 0.82), p(0.16, 0.82)] {
                painter.circle_filled(pt, 2.0, ICON_BLUE_DARK);
            }
            painter.line_segment([p(0.52, 0.56), p(0.88, 0.18)], Stroke::new(2.2_f32, ICON_AMBER));
        }
        SwIcon::SmartDimension => {
            painter.line_segment([p(0.18, 0.22), p(0.18, 0.82)], s1);
            painter.line_segment([p(0.82, 0.22), p(0.82, 0.82)], s1);
            painter.line_segment([p(0.18, 0.50), p(0.82, 0.50)], sblue);
            painter.line_segment([p(0.18, 0.50), p(0.30, 0.40)], sblue);
            painter.line_segment([p(0.18, 0.50), p(0.30, 0.60)], sblue);
            painter.line_segment([p(0.82, 0.50), p(0.70, 0.40)], sblue);
            painter.line_segment([p(0.82, 0.50), p(0.70, 0.60)], sblue);
            painter.rect_filled(Rect::from_center_size(p(0.50, 0.30), Vec2::new(w * 0.32, h * 0.18)), Rounding::same(1.0), ICON_AMBER_LIGHT);
        }
        SwIcon::SketchLine => {
            painter.line_segment([p(0.18, 0.78), p(0.82, 0.22)], sblue);
            painter.circle_filled(p(0.18, 0.78), 2.5, ICON_BLUE_DARK);
            painter.circle_filled(p(0.82, 0.22), 2.5, ICON_BLUE_DARK);
        }
        SwIcon::SketchCircle => {
            painter.circle_stroke(p(0.50, 0.50), w * 0.34, sblue);
            painter.circle_filled(p(0.50, 0.50), 2.2, ICON_BLUE_DARK);
            painter.circle_filled(p(0.84, 0.50), 2.0, ICON_AMBER);
        }
        SwIcon::SketchArc => {
            let pts: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let ang = std::f32::consts::PI * (0.15 + 0.70 * (i as f32 / 10.0));
                    p(0.50 + 0.34 * ang.cos(), 0.74 - 0.52 * ang.sin())
                })
                .collect();
            painter.add(Shape::line(pts, sblue));
            painter.circle_filled(p(0.80, 0.50), 2.2, ICON_BLUE_DARK);
            painter.circle_filled(p(0.20, 0.50), 2.2, ICON_BLUE_DARK);
            painter.circle_filled(p(0.50, 0.22), 2.2, ICON_AMBER);
        }
        SwIcon::SketchPolygon => {
            let hex: Vec<Pos2> = (0..6)
                .map(|i| {
                    let a = (i as f32) * std::f32::consts::TAU / 6.0 - 0.5;
                    p(0.50 + 0.35 * a.cos(), 0.50 + 0.35 * a.sin())
                })
                .collect();
            painter.add(Shape::convex_polygon(hex, Color32::from_rgba_unmultiplied(132, 189, 245, 55), sblue));
            painter.circle_filled(p(0.50, 0.50), 2.0, ICON_BLUE_DARK);
        }
        SwIcon::SketchFillet => {
            painter.line_segment([p(0.16, 0.80), p(0.16, 0.44)], s1);
            painter.line_segment([p(0.44, 0.16), p(0.84, 0.16)], s1);
            let arc: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 * (i as f32 / 8.0);
                    p(0.44 - 0.28 * a.cos(), 0.44 - 0.28 * a.sin())
                })
                .collect();
            painter.add(Shape::line(arc, Stroke::new(2.0_f32, ICON_RED)));
        }
        SwIcon::SketchTrim => {
            painter.line_segment([p(0.14, 0.50), p(0.86, 0.50)], sblue);
            painter.line_segment([p(0.50, 0.14), p(0.50, 0.50)], Stroke::new(1.4_f32, ICON_RED));
            painter.line_segment([p(0.50, 0.50), p(0.50, 0.86)], s1);
            painter.circle_stroke(p(0.74, 0.26), w * 0.10, Stroke::new(1.2_f32, ICON_GREY));
            painter.line_segment([p(0.64, 0.36), p(0.40, 0.60)], Stroke::new(1.4_f32, ICON_GREY));
        }
        SwIcon::SketchConvert => {
            painter.rect(Rect::from_min_max(p(0.14, 0.34), p(0.62, 0.82)), Rounding::ZERO, ICON_GREY_LIGHT, s1);
            painter.rect_stroke(Rect::from_min_max(p(0.36, 0.16), p(0.84, 0.64)), Rounding::ZERO, sblue);
        }
        SwIcon::SketchOffset => {
            painter.rect_stroke(Rect::from_min_max(p(0.28, 0.28), p(0.72, 0.72)), Rounding::ZERO, s1);
            painter.rect_stroke(Rect::from_min_max(p(0.14, 0.14), p(0.86, 0.86)), Rounding::ZERO, Stroke::new(1.5_f32, ICON_AMBER));
        }
        SwIcon::SketchMirror | SwIcon::MirrorFeature => {
            painter.line_segment([p(0.50, 0.10), p(0.50, 0.90)], Stroke::new(1.2_f32, ICON_RED));
            painter.rect(Rect::from_min_max(p(0.14, 0.28), p(0.40, 0.74)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.60, 0.28), p(0.86, 0.74)), Rounding::ZERO, ICON_AMBER_LIGHT, Stroke::new(1.1_f32, Color32::from_rgb(168, 120, 20)));
        }
        SwIcon::GridSolidPattern => {
            for i in 0..3{for j in 0..2{let x=0.1+i as f32*0.29;let y=0.18+j as f32*0.36;painter.rect(Rect::from_min_max(p(x,y),p(x+0.20,y+0.26)),Rounding::ZERO,if i==0&&j==0{ICON_BLUE_LIGHT}else{ICON_AMBER_LIGHT},s1);}}
        }
        SwIcon::SketchPattern | SwIcon::LinearPattern => {
            for (fx, fy, col) in [
                (0.16, 0.16, ICON_BLUE_LIGHT),
                (0.56, 0.16, ICON_AMBER_LIGHT),
                (0.16, 0.56, ICON_AMBER_LIGHT),
                (0.56, 0.56, ICON_AMBER_LIGHT),
            ] {
                painter.rect(Rect::from_min_max(p(fx, fy), p(fx + 0.28, fy + 0.28)), Rounding::ZERO, col, s1);
            }
        }
        SwIcon::SketchRotate => {
            painter.circle_filled(p(0.50,0.50),w*0.055,ICON_AMBER);
            painter.add(Shape::line((0..=14).map(|i|{let a=-0.85+i as f32*0.28;p(0.50+0.32*a.cos(),0.50-0.32*a.sin())}).collect(),sblue));
            painter.add(Shape::line(vec![p(0.18,0.27),p(0.18,0.51),p(0.39,0.42)],sblue));
        }
        SwIcon::SketchRelations => {
            painter.rect_filled(Rect::from_min_max(p(0.18, 0.22), p(0.54, 0.58)), Rounding::same(2.0), ICON_GREEN);
            painter.line_segment([p(0.26, 0.40), p(0.46, 0.40)], Stroke::new(1.6_f32, Color32::WHITE));
            painter.line_segment([p(0.48, 0.66), p(0.86, 0.66)], sblue);
            painter.line_segment([p(0.66, 0.48), p(0.66, 0.84)], sblue);
        }

        // ===== FEATURES COMMANDMANAGER =====
        SwIcon::ExtrudeBoss => {
            let top = vec![p(0.16, 0.46), p(0.52, 0.32), p(0.86, 0.46), p(0.50, 0.60)];
            let left = vec![p(0.16, 0.46), p(0.50, 0.60), p(0.50, 0.88), p(0.16, 0.74)];
            let right = vec![p(0.50, 0.60), p(0.86, 0.46), p(0.86, 0.74), p(0.50, 0.88)];
            painter.add(Shape::convex_polygon(top, ICON_AMBER_LIGHT, sb));
            painter.add(Shape::convex_polygon(left, ICON_AMBER, sb));
            painter.add(Shape::convex_polygon(right, ICON_BLUE_LIGHT, sb));
            painter.line_segment([p(0.50, 0.42), p(0.50, 0.12)], Stroke::new(2.0_f32, ICON_BLUE));
            painter.line_segment([p(0.50, 0.12), p(0.38, 0.24)], Stroke::new(1.8_f32, ICON_BLUE));
            painter.line_segment([p(0.50, 0.12), p(0.62, 0.24)], Stroke::new(1.8_f32, ICON_BLUE));
        }
        SwIcon::RevolveBoss => {
            painter.line_segment([p(0.50, 0.10), p(0.50, 0.90)], Stroke::new(1.2_f32, ICON_RED));
            painter.rect(Rect::from_min_max(p(0.52, 0.24), p(0.84, 0.76)), Rounding::same(3.0), ICON_AMBER_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.18, 0.32), p(0.48, 0.68)), Rounding::same(2.0), ICON_BLUE_LIGHT, sb);
        }
        SwIcon::SweepBoss => {
            let curve: Vec<Pos2> = vec![p(0.18, 0.82), p(0.28, 0.50), p(0.56, 0.44), p(0.82, 0.18)];
            painter.add(Shape::line(curve.clone(), Stroke::new(5.5_f32, ICON_BLUE_LIGHT)));
            painter.add(Shape::line(curve, Stroke::new(1.4_f32, ICON_BLUE_DARK)));
            painter.circle(p(0.18, 0.82), 3.2, ICON_AMBER, sb);
        }
        SwIcon::LoftBoss => {
            let poly = vec![p(0.22, 0.22), p(0.78, 0.22), p(0.88, 0.80), p(0.12, 0.80)];
            painter.add(Shape::convex_polygon(poly, ICON_BLUE_LIGHT, sb));
            painter.line_segment([p(0.18, 0.50), p(0.82, 0.50)], Stroke::new(1.1_f32, ICON_AMBER));
        }
        SwIcon::ExtrudeCut => {
            let top = vec![p(0.16, 0.40), p(0.50, 0.24), p(0.84, 0.40), p(0.50, 0.56)];
            let left = vec![p(0.16, 0.40), p(0.50, 0.56), p(0.50, 0.86), p(0.16, 0.70)];
            let right = vec![p(0.50, 0.56), p(0.84, 0.40), p(0.84, 0.70), p(0.50, 0.86)];
            painter.add(Shape::convex_polygon(top, ICON_GREY_LIGHT, s1));
            painter.add(Shape::convex_polygon(left, ICON_BLUE_LIGHT, sb));
            painter.add(Shape::convex_polygon(right, ICON_GREY_LIGHT, s1));
            painter.rect_filled(Rect::from_center_size(p(0.50, 0.40), Vec2::new(w * 0.22, h * 0.14)), Rounding::ZERO, ICON_RED);
            painter.line_segment([p(0.50, 0.10), p(0.50, 0.40)], Stroke::new(1.8_f32, ICON_RED));
        }
        SwIcon::HoleWizard => {
            painter.rect(Rect::from_min_max(p(0.16, 0.46), p(0.84, 0.84)), Rounding::ZERO, ICON_GREY_LIGHT, s1);
            painter.rect_filled(Rect::from_min_max(p(0.40, 0.46), p(0.60, 0.84)), Rounding::ZERO, Color32::WHITE);
            let drill = vec![p(0.36, 0.12), p(0.64, 0.12), p(0.50, 0.54)];
            painter.add(Shape::convex_polygon(drill, ICON_BLUE, sb));
        }
        SwIcon::FeatureFillet => {
            painter.rect(Rect::from_min_max(p(0.16, 0.20), p(0.84, 0.84)), Rounding::same(6.0), ICON_BLUE_LIGHT, sb);
            painter.line_segment([p(0.24, 0.22), p(0.76, 0.22)], Stroke::new(2.2_f32, ICON_AMBER));
        }
        SwIcon::FeatureChamfer => {
            let poly = vec![p(0.36, 0.18), p(0.84, 0.18), p(0.84, 0.84), p(0.16, 0.84), p(0.16, 0.38)];
            painter.add(Shape::convex_polygon(poly, ICON_BLUE_LIGHT, sb));
            painter.line_segment([p(0.16, 0.38), p(0.36, 0.18)], Stroke::new(2.2_f32, ICON_AMBER));
        }
        SwIcon::ShellHollow => {
            painter.rect(Rect::from_min_max(p(0.14, 0.18), p(0.86, 0.84)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.26, 0.30), p(0.74, 0.72)), Rounding::ZERO, Color32::WHITE, sb);
        }
        SwIcon::RefPlane | SwIcon::TreePlane => {
            let dia = vec![p(0.24, 0.22), p(0.86, 0.14), p(0.76, 0.78), p(0.14, 0.86)];
            painter.add(Shape::convex_polygon(dia, Color32::from_rgba_unmultiplied(132, 189, 245, 140), Stroke::new(1.1_f32, ICON_BLUE)));
        }
        SwIcon::Equations => {
            painter.rect(Rect::from_min_max(p(0.16, 0.16), p(0.84, 0.84)), Rounding::same(2.0), Color32::WHITE, s1);
            painter.line_segment([p(0.70, 0.26), p(0.30, 0.26)], Stroke::new(1.8_f32, ICON_BLUE_DARK));
            painter.line_segment([p(0.30, 0.26), p(0.56, 0.50)], Stroke::new(1.8_f32, ICON_BLUE_DARK));
            painter.line_segment([p(0.56, 0.50), p(0.30, 0.74)], Stroke::new(1.8_f32, ICON_BLUE_DARK));
            painter.line_segment([p(0.30, 0.74), p(0.70, 0.74)], Stroke::new(1.8_f32, ICON_BLUE_DARK));
        }

        // ===== DRAWING COMMANDMANAGER =====
        SwIcon::DrawingSheet => {
            painter.add(Shape::convex_polygon(vec![p(0.18,0.07),p(0.68,0.07),p(0.85,0.25),p(0.85,0.92),p(0.18,0.92)],Color32::WHITE,sb));
            painter.line_segment([p(0.68,0.07),p(0.68,0.25)],sblue);painter.line_segment([p(0.68,0.25),p(0.85,0.25)],sblue);
            painter.rect_stroke(Rect::from_min_max(p(0.29,0.36),p(0.73,0.69)),Rounding::ZERO,sblue);
            painter.line_segment([p(0.29,0.79),p(0.72,0.79)],s1);
        }
        SwIcon::ViewPaletteIcon => {
            painter.rect(Rect::from_min_max(p(0.10, 0.14), p(0.90, 0.86)), Rounding::ZERO, Color32::WHITE, s1);
            painter.rect(Rect::from_min_max(p(0.18, 0.22), p(0.48, 0.48)), Rounding::ZERO, ICON_BLUE_LIGHT, Stroke::new(1.0_f32, ICON_BLUE_DARK));
            painter.rect(Rect::from_min_max(p(0.18, 0.54), p(0.48, 0.78)), Rounding::ZERO, ICON_GREY_LIGHT, Stroke::new(1.0_f32, ICON_GREY));
            painter.rect(Rect::from_min_max(p(0.56, 0.22), p(0.82, 0.48)), Rounding::ZERO, ICON_AMBER_LIGHT, Stroke::new(1.0_f32, ICON_GREY));
            painter.rect_stroke(Rect::from_min_max(p(0.56, 0.62), p(0.84, 0.80)), Rounding::ZERO, Stroke::new(1.0_f32, ICON_BLUE));
        }
        SwIcon::ProjectedView => {
            painter.rect(Rect::from_min_max(p(0.14, 0.28), p(0.46, 0.74)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.58, 0.28), p(0.86, 0.74)), Rounding::ZERO, ICON_AMBER_LIGHT, s1);
            painter.line_segment([p(0.46, 0.50), p(0.58, 0.50)], Stroke::new(1.5_f32, ICON_GREEN));
        }
        SwIcon::DetailCircleView => {
            painter.circle_stroke(p(0.42, 0.56), w * 0.26, sblue);
            painter.circle(p(0.72, 0.28), w * 0.16, ICON_AMBER_LIGHT, sb);
            painter.line_segment([p(0.56, 0.42), p(0.62, 0.36)], sblue);
        }
        SwIcon::PartKernelSolid => {
            painter.add(egui::Shape::convex_polygon(vec![p(0.13,0.36),p(0.50,0.17),p(0.86,0.36),p(0.50,0.54)],ICON_BLUE_LIGHT,sblue));
            painter.add(egui::Shape::convex_polygon(vec![p(0.13,0.36),p(0.50,0.54),p(0.50,0.87),p(0.13,0.68)],ICON_AMBER_LIGHT,sb));
            painter.add(egui::Shape::convex_polygon(vec![p(0.50,0.54),p(0.86,0.36),p(0.86,0.68),p(0.50,0.87)],ICON_BLUE_LIGHT,sblue));
            painter.circle_filled(p(0.82,0.80),w*0.13,ICON_GREEN);
        }
        SwIcon::GlobalSketchSolver => {
            for (a,b) in [((0.18,0.22),(0.80,0.22)),((0.80,0.22),(0.80,0.78)),((0.80,0.78),(0.18,0.78)),((0.18,0.78),(0.18,0.22))]{painter.line_segment([p(a.0,a.1),p(b.0,b.1)],sblue);}
            for (x,y) in [(0.18,0.22),(0.80,0.22),(0.80,0.78),(0.18,0.78)]{painter.circle_filled(p(x,y),2.3,ICON_GREEN);}
            painter.line_segment([p(0.35,0.50),p(0.46,0.63)],sb);painter.line_segment([p(0.46,0.63),p(0.66,0.37)],sb);
        }
        SwIcon::TechDrawKernel => {
            painter.rect(Rect::from_min_max(p(0.13,0.12),p(0.85,0.88)),Rounding::same(1.0),Color32::WHITE,s1);
            painter.circle_stroke(p(0.42,0.50),w*0.21,sblue);for y in [0.36,0.64]{painter.line_segment([p(0.62,y),p(0.79,y)],sb);}
            painter.line_segment([p(0.22,0.82),p(0.72,0.18)],Stroke::new(1.4_f32,ICON_GREEN));
        }
        SwIcon::LinkedLeader => {
            painter.rect(Rect::from_min_max(p(0.39,0.12),p(0.90,0.48)), Rounding::same(1.0), ICON_AMBER_LIGHT,sb);
            painter.line_segment([p(0.22,0.82),p(0.39,0.30)],sblue);
            painter.line_segment([p(0.22,0.82),p(0.15,0.62)],sblue);painter.line_segment([p(0.22,0.82),p(0.40,0.70)],sblue);
            painter.line_segment([p(0.48,0.30),p(0.82,0.30)],sb);
        }
        SwIcon::NoteAnnotation => {
            painter.rect(Rect::from_min_max(p(0.16, 0.16), p(0.84, 0.84)), Rounding::same(2.0), Color32::from_rgb(254, 249, 195), s1);
            painter.text(p(0.50, 0.50), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(w * 0.55), ICON_BLUE_DARK);
        }
        SwIcon::BalloonCallout => {
            painter.circle(p(0.62, 0.34), w * 0.24, Color32::WHITE, sb);
            painter.text(p(0.62, 0.34), egui::Align2::CENTER_CENTER, "1", egui::FontId::proportional(w * 0.32), ICON_BLUE_DARK);
            painter.line_segment([p(0.44, 0.50), p(0.16, 0.84)], sb);
            painter.circle_filled(p(0.16, 0.84), 2.2, ICON_BLUE_DARK);
        }
        SwIcon::CenterlineMark => {
            painter.line_segment([p(0.50, 0.14), p(0.50, 0.86)], Stroke::new(1.3_f32, ICON_RED));
            painter.line_segment([p(0.14, 0.50), p(0.86, 0.50)], Stroke::new(1.3_f32, ICON_RED));
            painter.circle_stroke(p(0.50, 0.50), w * 0.22, sblue);
        }

        // ===== PROPS / GOVERNANCE =====
        SwIcon::DualTags => {
            painter.rect(Rect::from_min_max(p(0.10, 0.18), p(0.62, 0.54)), Rounding::same(2.0), ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.38, 0.46), p(0.90, 0.82)), Rounding::same(2.0), ICON_AMBER_LIGHT, Stroke::new(1.2_f32, Color32::from_rgb(168, 120, 20)));
            painter.line_segment([p(0.36, 0.54), p(0.62, 0.46)], Stroke::new(1.5_f32, ICON_GREEN));
        }
        SwIcon::RuleBolt => {
            let bolt = vec![p(0.56, 0.10), p(0.24, 0.54), p(0.50, 0.54), p(0.42, 0.90), p(0.76, 0.44), p(0.50, 0.44)];
            painter.add(Shape::line(bolt, Stroke::new(2.0_f32, ICON_AMBER)));
            painter.circle_filled(p(0.50, 0.50), w * 0.14, ICON_BLUE);
        }

        // ===== SIMULATION COMMANDMANAGER =====
        SwIcon::SimFixture => {
            painter.rect(Rect::from_min_max(p(0.14, 0.66), p(0.86, 0.84)), Rounding::ZERO, ICON_GREY_LIGHT, s1);
            for fx in [0.30, 0.50, 0.70] {
                painter.line_segment([p(fx, 0.24), p(fx, 0.64)], Stroke::new(1.8_f32, ICON_GREEN));
                painter.line_segment([p(fx, 0.64), p(fx - 0.08, 0.52)], Stroke::new(1.5_f32, ICON_GREEN));
                painter.line_segment([p(fx, 0.64), p(fx + 0.08, 0.52)], Stroke::new(1.5_f32, ICON_GREEN));
            }
        }
        SwIcon::SimLoad => {
            painter.rect(Rect::from_min_max(p(0.14, 0.64), p(0.86, 0.84)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            for fx in [0.30, 0.50, 0.70] {
                painter.line_segment([p(fx, 0.14), p(fx, 0.58)], Stroke::new(1.8_f32, ICON_PURPLE));
                painter.line_segment([p(fx, 0.58), p(fx - 0.08, 0.46)], Stroke::new(1.5_f32, ICON_PURPLE));
                painter.line_segment([p(fx, 0.58), p(fx + 0.08, 0.46)], Stroke::new(1.5_f32, ICON_PURPLE));
            }
        }
        SwIcon::SimMesh => {
            let r = Rect::from_min_max(p(0.16, 0.16), p(0.84, 0.84));
            painter.rect(r, Rounding::ZERO, Color32::from_rgba_unmultiplied(132, 189, 245, 75), sb);
            painter.line_segment([p(0.16, 0.50), p(0.84, 0.50)], sb);
            painter.line_segment([p(0.50, 0.16), p(0.50, 0.84)], sb);
            painter.line_segment([p(0.16, 0.16), p(0.84, 0.84)], Stroke::new(0.9_f32, ICON_BLUE));
            painter.line_segment([p(0.50, 0.16), p(0.84, 0.50)], Stroke::new(0.9_f32, ICON_BLUE));
            painter.line_segment([p(0.16, 0.50), p(0.50, 0.84)], Stroke::new(0.9_f32, ICON_BLUE));
        }
        SwIcon::FeaStress => {
            let r = Rect::from_min_max(p(0.14, 0.18), p(0.86, 0.82));
            painter.rect_filled(Rect::from_min_max(p(0.14, 0.18), p(0.38, 0.82)), Rounding::ZERO, ICON_BLUE);
            painter.rect_filled(Rect::from_min_max(p(0.38, 0.18), p(0.62, 0.82)), Rounding::ZERO, ICON_GREEN);
            painter.rect_filled(Rect::from_min_max(p(0.62, 0.18), p(0.86, 0.82)), Rounding::ZERO, ICON_RED);
            painter.rect_stroke(r, Rounding::ZERO, s1);
            painter.line_segment([p(0.14, 0.50), p(0.86, 0.50)], Stroke::new(0.8_f32, Color32::WHITE));
        }
        SwIcon::FeaThermal => {
            painter.circle_filled(p(0.50, 0.72), w * 0.18, ICON_RED);
            painter.rect(Rect::from_min_max(p(0.42, 0.14), p(0.58, 0.68)), Rounding::same(3.0), ICON_AMBER_LIGHT, Stroke::new(1.1_f32, ICON_RED));
        }
        SwIcon::FeaChem => {
            let flask = vec![p(0.40, 0.16), p(0.60, 0.16), p(0.84, 0.84), p(0.16, 0.84)];
            painter.add(Shape::convex_polygon(flask, Color32::from_rgb(167, 243, 208), Stroke::new(1.2_f32, ICON_GREEN)));
        }
        SwIcon::FeaEmc => {
            painter.circle_stroke(p(0.50, 0.50), w * 0.36, Stroke::new(1.3_f32, ICON_BLUE));
            painter.circle_stroke(p(0.50, 0.50), w * 0.20, Stroke::new(1.3_f32, ICON_AMBER));
            painter.circle_filled(p(0.50, 0.50), w * 0.08, ICON_BLUE_DARK);
        }

        // ===== ASSEMBLY COMMANDMANAGER =====
        SwIcon::InsertComponent => {
            painter.rect(Rect::from_min_max(p(0.26, 0.34), p(0.84, 0.84)), Rounding::same(1.0), ICON_BLUE_LIGHT, sb);
            painter.line_segment([p(0.24, 0.14), p(0.24, 0.42)], Stroke::new(2.0_f32, ICON_GREEN));
            painter.line_segment([p(0.10, 0.28), p(0.38, 0.28)], Stroke::new(2.0_f32, ICON_GREEN));
        }
        SwIcon::AssemblyMates | SwIcon::TreeAssembly => {
            painter.rect(Rect::from_min_max(p(0.12, 0.16), p(0.58, 0.58)), Rounding::same(1.0), ICON_AMBER_LIGHT, Stroke::new(1.1_f32, Color32::from_rgb(160, 110, 20)));
            painter.rect(Rect::from_min_max(p(0.42, 0.42), p(0.88, 0.84)), Rounding::same(1.0), ICON_BLUE_LIGHT, sb);
        }
        SwIcon::ExplodedView => {
            painter.rect(Rect::from_min_max(p(0.12, 0.12), p(0.42, 0.42)), Rounding::ZERO, ICON_AMBER_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.58, 0.58), p(0.88, 0.88)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.line_segment([p(0.42, 0.42), p(0.58, 0.58)], Stroke::new(1.4_f32, ICON_RED));
        }
        SwIcon::ClearanceCheck => {
            painter.rect(Rect::from_min_max(p(0.12, 0.24), p(0.36, 0.78)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.64, 0.24), p(0.88, 0.78)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.line_segment([p(0.38, 0.50), p(0.62, 0.50)], Stroke::new(1.8_f32, ICON_GREEN));
        }

        // ===== MOTION / QTO / COSTING / AI / PHASE4 =====
        SwIcon::Motion4D => {
            painter.circle(p(0.50, 0.50), w * 0.36, Color32::WHITE, sb);
            let tri = vec![p(0.42, 0.30), p(0.72, 0.50), p(0.42, 0.70)];
            painter.add(Shape::convex_polygon(tri, ICON_GREEN, Stroke::new(1.0_f32, ICON_GREEN)));
        }
        SwIcon::QtoMeasure => {
            painter.rect(Rect::from_min_max(p(0.14, 0.34), p(0.86, 0.68)), Rounding::ZERO, ICON_AMBER_LIGHT, s1);
            for t in [0.28, 0.42, 0.56, 0.70] {
                painter.line_segment([p(t, 0.34), p(t, 0.52)], s1);
            }
        }
        SwIcon::MassScale => {
            painter.line_segment([p(0.50, 0.16), p(0.50, 0.84)], s1);
            painter.line_segment([p(0.18, 0.34), p(0.82, 0.34)], sb);
            painter.line_segment([p(0.30, 0.84), p(0.70, 0.84)], s1);
            painter.circle_filled(p(0.24, 0.54), w * 0.11, ICON_AMBER);
            painter.circle_filled(p(0.76, 0.54), w * 0.11, ICON_BLUE_LIGHT);
        }
        SwIcon::CarbonLeaf => {
            let leaf = vec![p(0.20, 0.78), p(0.36, 0.26), p(0.82, 0.18), p(0.66, 0.72)];
            painter.add(Shape::convex_polygon(leaf, Color32::from_rgb(134, 239, 172), Stroke::new(1.2_f32, ICON_GREEN)));
            painter.line_segment([p(0.20, 0.78), p(0.72, 0.28)], Stroke::new(1.2_f32, ICON_GREEN));
        }
        SwIcon::CostingBoq => {
            let g = Rect::from_min_max(p(0.14, 0.16), p(0.86, 0.84));
            painter.rect(g, Rounding::ZERO, Color32::WHITE, s1);
            painter.rect_filled(Rect::from_min_max(p(0.14, 0.16), p(0.86, 0.34)), Rounding::ZERO, ICON_BLUE_LIGHT);
            painter.line_segment([p(0.14, 0.52), p(0.86, 0.52)], s1);
            painter.line_segment([p(0.14, 0.68), p(0.86, 0.68)], s1);
            painter.line_segment([p(0.52, 0.16), p(0.52, 0.84)], s1);
        }
        SwIcon::CurrencyFx => {
            painter.circle(p(0.50, 0.50), w * 0.36, ICON_AMBER_LIGHT, Stroke::new(1.2_f32, Color32::from_rgb(168, 120, 20)));
            painter.text(p(0.50, 0.50), egui::Align2::CENTER_CENTER, "$", egui::FontId::proportional(w * 0.48), Color32::from_rgb(120, 75, 10));
        }
        SwIcon::AiSparkCube => {
            painter.rect(Rect::from_min_max(p(0.20, 0.28), p(0.76, 0.84)), Rounding::same(2.0), ICON_BLUE_LIGHT, sb);
            painter.line_segment([p(0.74, 0.12), p(0.74, 0.36)], Stroke::new(1.6_f32, ICON_AMBER));
            painter.line_segment([p(0.62, 0.24), p(0.86, 0.24)], Stroke::new(1.6_f32, ICON_AMBER));
        }
        SwIcon::DxfConvert => {
            painter.rect(Rect::from_min_max(p(0.10, 0.36), p(0.44, 0.80)), Rounding::ZERO, Color32::WHITE, s1);
            painter.rect(Rect::from_min_max(p(0.56, 0.20), p(0.90, 0.64)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.line_segment([p(0.38, 0.54), p(0.62, 0.42)], Stroke::new(1.8_f32, ICON_GREEN));
        }
        SwIcon::ExportArrow => {
            painter.rect(Rect::from_min_max(p(0.14, 0.28), p(0.68, 0.84)), Rounding::same(1.0), ICON_GREY_LIGHT, s1);
            painter.line_segment([p(0.44, 0.54), p(0.86, 0.16)], Stroke::new(2.0_f32, ICON_BLUE));
            painter.line_segment([p(0.66, 0.16), p(0.86, 0.16)], Stroke::new(1.8_f32, ICON_BLUE));
            painter.line_segment([p(0.86, 0.16), p(0.86, 0.36)], Stroke::new(1.8_f32, ICON_BLUE));
        }
        SwIcon::ParetoChart => {
            painter.line_segment([p(0.16, 0.82), p(0.86, 0.82)], s1);
            painter.line_segment([p(0.16, 0.82), p(0.16, 0.16)], s1);
            painter.line_segment([p(0.24, 0.28), p(0.46, 0.54)], Stroke::new(1.6_f32, ICON_GREEN));
            painter.line_segment([p(0.46, 0.54), p(0.78, 0.72)], Stroke::new(1.6_f32, ICON_GREEN));
            painter.circle_filled(p(0.46, 0.54), 2.5, ICON_RED);
        }
        SwIcon::VoDiff => {
            painter.rect(Rect::from_min_max(p(0.14, 0.20), p(0.54, 0.80)), Rounding::ZERO, Color32::WHITE, s1);
            painter.rect(Rect::from_min_max(p(0.46, 0.20), p(0.86, 0.80)), Rounding::ZERO, ICON_AMBER_LIGHT, Stroke::new(1.1_f32, Color32::from_rgb(168, 120, 20)));
        }
        SwIcon::ClearX => {
            painter.line_segment([p(0.22, 0.22), p(0.78, 0.78)], Stroke::new(2.0_f32, ICON_RED));
            painter.line_segment([p(0.78, 0.22), p(0.22, 0.78)], Stroke::new(2.0_f32, ICON_RED));
        }
        SwIcon::CheckOk => {
            painter.line_segment([p(0.18, 0.52), p(0.42, 0.78)], Stroke::new(2.2_f32, ICON_GREEN));
            painter.line_segment([p(0.42, 0.78), p(0.84, 0.24)], Stroke::new(2.2_f32, ICON_GREEN));
        }

        // ===== MANAGER PANE TABS & TREE =====
        SwIcon::TabFeatureTree => {
            painter.line_segment([p(0.24, 0.18), p(0.24, 0.80)], s1);
            for fy in [0.24, 0.50, 0.76] {
                painter.line_segment([p(0.24, fy), p(0.44, fy)], s1);
                painter.rect_filled(Rect::from_min_max(p(0.44, fy - 0.08), p(0.84, fy + 0.08)), Rounding::ZERO, ICON_BLUE);
            }
        }
        SwIcon::TabPropertyMgr => {
            painter.rect(Rect::from_min_max(p(0.18, 0.14), p(0.82, 0.86)), Rounding::same(1.0), Color32::WHITE, s1);
            painter.rect_filled(Rect::from_min_max(p(0.26, 0.26), p(0.74, 0.42)), Rounding::ZERO, ICON_GREEN);
            painter.line_segment([p(0.26, 0.56), p(0.74, 0.56)], sb);
            painter.line_segment([p(0.26, 0.72), p(0.64, 0.72)], s1);
        }
        SwIcon::TabConfigCbs => {
            painter.rect_filled(Rect::from_min_max(p(0.36, 0.14), p(0.64, 0.36)), Rounding::ZERO, ICON_AMBER);
            painter.line_segment([p(0.50, 0.36), p(0.50, 0.54)], s1);
            painter.line_segment([p(0.24, 0.54), p(0.76, 0.54)], s1);
            painter.rect_filled(Rect::from_min_max(p(0.14, 0.62), p(0.38, 0.84)), Rounding::ZERO, ICON_BLUE);
            painter.rect_filled(Rect::from_min_max(p(0.62, 0.62), p(0.86, 0.84)), Rounding::ZERO, ICON_GREEN);
        }
        SwIcon::TabDisplayMgr | SwIcon::BeachBallAppearance => {
            let c = p(0.50, 0.50);
            let r = w * 0.38;
            painter.circle_filled(c, r, ICON_BLUE_LIGHT);
            painter.add(Shape::convex_polygon(vec![c, p(0.50, 0.12), p(0.86, 0.46)], ICON_RED, Stroke::NONE));
            painter.add(Shape::convex_polygon(vec![c, p(0.16, 0.66), p(0.50, 0.88)], ICON_AMBER, Stroke::NONE));
            painter.circle_stroke(c, r, Stroke::new(1.0_f32, ICON_GREY));
        }
        SwIcon::TreeOrigin => {
            let c = p(0.50, 0.50);
            painter.line_segment([c, p(0.86, 0.50)], Stroke::new(1.3_f32, ICON_BLUE));
            painter.line_segment([c, p(0.50, 0.14)], Stroke::new(1.3_f32, ICON_BLUE));
            painter.line_segment([c, p(0.24, 0.78)], Stroke::new(1.3_f32, ICON_BLUE));
            painter.circle_filled(c, 2.0, ICON_BLUE_DARK);
        }
        SwIcon::TreePart => {
            let top = vec![p(0.18, 0.36), p(0.50, 0.20), p(0.82, 0.36), p(0.50, 0.52)];
            let left = vec![p(0.18, 0.36), p(0.50, 0.52), p(0.50, 0.84), p(0.18, 0.68)];
            let right = vec![p(0.50, 0.52), p(0.82, 0.36), p(0.82, 0.68), p(0.50, 0.84)];
            painter.add(Shape::convex_polygon(top, ICON_BLUE_LIGHT, Stroke::new(0.8_f32, ICON_BLUE_DARK)));
            painter.add(Shape::convex_polygon(left, ICON_AMBER_LIGHT, Stroke::new(0.8_f32, ICON_BLUE_DARK)));
            painter.add(Shape::convex_polygon(right, ICON_BLUE, Stroke::new(0.8_f32, ICON_BLUE_DARK)));
        }
        SwIcon::TreeMaterial => {
            painter.circle_filled(p(0.50, 0.50), w * 0.34, ICON_GREY_LIGHT);
            painter.circle_stroke(p(0.50, 0.50), w * 0.34, s1);
            painter.circle_filled(p(0.40, 0.38), w * 0.10, Color32::WHITE);
        }

        // ===== DISPLAY PANE & HEADS-UP TOOLBAR =====
        SwIcon::EyeVisible => {
            painter.add(Shape::convex_polygon(vec![p(0.12, 0.50), p(0.50, 0.22), p(0.88, 0.50), p(0.50, 0.78)], Color32::WHITE, Stroke::new(1.1_f32, ICON_BLUE)));
            painter.circle_filled(p(0.50, 0.50), w * 0.16, ICON_BLUE);
        }
        SwIcon::EyeHidden => {
            painter.add(Shape::convex_polygon(vec![p(0.12, 0.50), p(0.50, 0.24), p(0.88, 0.50), p(0.50, 0.76)], Color32::TRANSPARENT, Stroke::new(1.0_f32, ICON_GREY_LIGHT)));
            painter.line_segment([p(0.18, 0.82), p(0.82, 0.18)], Stroke::new(1.2_f32, ICON_GREY));
        }
        SwIcon::ZoomFit => {
            painter.rect_stroke(Rect::from_min_max(p(0.16, 0.16), p(0.70, 0.70)), Rounding::ZERO, sb);
            painter.circle_stroke(p(0.56, 0.56), w * 0.20, Stroke::new(1.3_f32, ICON_BLUE_DARK));
            painter.line_segment([p(0.70, 0.70), p(0.88, 0.88)], Stroke::new(1.8_f32, ICON_BLUE_DARK));
        }
        SwIcon::SectionCut => {
            painter.rect(Rect::from_min_max(p(0.14, 0.22), p(0.50, 0.82)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.50, 0.22), p(0.86, 0.82)), Rounding::ZERO, Color32::from_rgba_unmultiplied(234, 88, 12, 180), Stroke::new(1.1_f32, ICON_RED));
            painter.line_segment([p(0.50, 0.10), p(0.50, 0.90)], Stroke::new(1.6_f32, ICON_RED));
        }
        SwIcon::ViewCubeIcon => {
            painter.add(Shape::convex_polygon(vec![p(0.16, 0.36), p(0.50, 0.18), p(0.84, 0.36), p(0.50, 0.54)], Color32::WHITE, sb));
            painter.add(Shape::convex_polygon(vec![p(0.16, 0.36), p(0.50, 0.54), p(0.50, 0.86), p(0.16, 0.68)], ICON_BLUE_LIGHT, sb));
            painter.add(Shape::convex_polygon(vec![p(0.50, 0.54), p(0.84, 0.36), p(0.84, 0.68), p(0.50, 0.86)], ICON_GREY_LIGHT, sb));
        }
        SwIcon::DisplayShaded => {
            painter.rect(Rect::from_min_max(p(0.18, 0.20), p(0.82, 0.82)), Rounding::ZERO, ICON_BLUE_LIGHT, Stroke::new(1.4_f32, Color32::from_rgb(30, 41, 59)));
        }
        SwIcon::DisplayWireframe => {
            painter.rect_stroke(Rect::from_min_max(p(0.18, 0.20), p(0.82, 0.82)), Rounding::ZERO, Stroke::new(1.2_f32, ICON_BLUE_DARK));
            painter.line_segment([p(0.18, 0.20), p(0.82, 0.82)], Stroke::new(0.8_f32, ICON_GREY));
        }
        SwIcon::QuadViews => {
            painter.rect(Rect::from_min_max(p(0.14, 0.14), p(0.48, 0.48)), Rounding::ZERO, ICON_BLUE_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.52, 0.14), p(0.86, 0.48)), Rounding::ZERO, ICON_AMBER_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.14, 0.52), p(0.48, 0.86)), Rounding::ZERO, ICON_GREY_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.52, 0.52), p(0.86, 0.86)), Rounding::ZERO, Color32::WHITE, s1);
        }
        SwIcon::SceneMonitor => {
            painter.rect(Rect::from_min_max(p(0.14, 0.16), p(0.86, 0.70)), Rounding::same(1.0), ICON_BLUE_LIGHT, s1);
            painter.line_segment([p(0.50, 0.70), p(0.50, 0.84)], s1);
            painter.line_segment([p(0.32, 0.84), p(0.68, 0.84)], s1);
        }
        SwIcon::DesignLibraryBooks => {
            painter.rect(Rect::from_min_max(p(0.14, 0.18), p(0.38, 0.84)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.40, 0.24), p(0.62, 0.84)), Rounding::ZERO, ICON_AMBER_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.64, 0.16), p(0.86, 0.84)), Rounding::ZERO, ICON_GREEN, s1);
        }
        SwIcon::SketchSlot => {
            painter.rect(Rect::from_min_max(p(0.14, 0.34), p(0.86, 0.66)), Rounding::same(w * 0.16), Color32::TRANSPARENT, sb);
            painter.circle_filled(p(0.30, 0.50), w * 0.05, ICON_BLUE_DARK);
            painter.circle_filled(p(0.70, 0.50), w * 0.05, ICON_BLUE_DARK);
            painter.line_segment([p(0.30, 0.50), p(0.70, 0.50)], Stroke::new(0.8_f32, ICON_GREY));
        }
        SwIcon::SketchSpline => {
            let pts = vec![p(0.14, 0.72), p(0.34, 0.24), p(0.64, 0.74), p(0.86, 0.28)];
            painter.add(Shape::line(pts.clone(), sb));
            for pt in pts {
                painter.circle_filled(pt, w * 0.05, ICON_AMBER);
            }
        }
        SwIcon::SketchText => {
            painter.text(p(0.50, 0.44), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(w * 0.62), ICON_BLUE_DARK);
            painter.line_segment([p(0.16, 0.82), p(0.84, 0.82)], sb);
        }
        SwIcon::FeatureRib => {
            painter.rect(Rect::from_min_max(p(0.16, 0.68), p(0.84, 0.84)), Rounding::ZERO, ICON_GREY_LIGHT, s1);
            painter.rect(Rect::from_min_max(p(0.16, 0.18), p(0.32, 0.68)), Rounding::ZERO, ICON_GREY_LIGHT, s1);
            painter.add(Shape::convex_polygon(vec![p(0.32, 0.28), p(0.76, 0.68), p(0.32, 0.68)], ICON_AMBER_LIGHT, Stroke::new(1.2_f32, ICON_AMBER)));
        }
        SwIcon::FeatureDraft => {
            painter.add(Shape::convex_polygon(vec![p(0.24, 0.20), p(0.76, 0.20), p(0.84, 0.80), p(0.16, 0.80)], ICON_AMBER_LIGHT, s1));
            painter.line_segment([p(0.76, 0.20), p(0.84, 0.80)], Stroke::new(1.6_f32, ICON_BLUE));
            painter.line_segment([p(0.76, 0.20), p(0.76, 0.80)], Stroke::new(0.8_f32, ICON_GREY));
        }
        SwIcon::CurveHelix => {
            let pts = vec![p(0.22, 0.80), p(0.78, 0.68), p(0.22, 0.56), p(0.78, 0.44), p(0.22, 0.32), p(0.78, 0.20)];
            painter.add(Shape::line(pts, sb));
            painter.circle_filled(p(0.78, 0.20), w * 0.05, ICON_GREEN);
        }
        SwIcon::GdtTolerance => {
            painter.rect(Rect::from_min_max(p(0.10, 0.32), p(0.90, 0.68)), Rounding::ZERO, Color32::WHITE, s1);
            painter.line_segment([p(0.38, 0.32), p(0.38, 0.68)], s1);
            painter.line_segment([p(0.68, 0.32), p(0.68, 0.68)], s1);
            painter.circle_stroke(p(0.24, 0.50), w * 0.09, sb);
            painter.text(p(0.53, 0.50), egui::Align2::CENTER_CENTER, "0.1", egui::FontId::proportional(w * 0.24), ICON_BLUE_DARK);
            painter.text(p(0.79, 0.50), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(w * 0.28), ICON_BLUE_DARK);
        }
        SwIcon::DatumFeature => {
            painter.rect(Rect::from_min_max(p(0.28, 0.14), p(0.72, 0.56)), Rounding::ZERO, Color32::WHITE, sb);
            painter.text(p(0.50, 0.35), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(w * 0.36), ICON_BLUE_DARK);
            painter.line_segment([p(0.50, 0.56), p(0.50, 0.78)], sb);
            painter.add(Shape::convex_polygon(vec![p(0.34, 0.86), p(0.66, 0.86), p(0.50, 0.72)], ICON_BLUE_DARK, Stroke::NONE));
        }
        SwIcon::IndustryCatalog => {
            painter.rect(Rect::from_min_max(p(0.14, 0.34), p(0.46, 0.84)), Rounding::ZERO, ICON_BLUE_LIGHT, sb);
            painter.rect(Rect::from_min_max(p(0.50, 0.16), p(0.86, 0.84)), Rounding::ZERO, ICON_AMBER_LIGHT, s1);
            painter.rect_filled(Rect::from_min_max(p(0.22, 0.44), p(0.38, 0.54)), Rounding::ZERO, Color32::WHITE);
            painter.rect_filled(Rect::from_min_max(p(0.58, 0.28), p(0.78, 0.40)), Rounding::ZERO, Color32::WHITE);
            painter.rect_filled(Rect::from_min_max(p(0.58, 0.50), p(0.78, 0.62)), Rounding::ZERO, Color32::WHITE);
        }
        SwIcon::ProbeSensor => {
            painter.line_segment([p(0.20, 0.80), p(0.68, 0.32)], Stroke::new(2.0_f32, ICON_BLUE_DARK));
            painter.circle(p(0.74, 0.26), w * 0.12, ICON_AMBER_LIGHT, Stroke::new(1.2_f32, ICON_AMBER));
            painter.circle_filled(p(0.20, 0.80), w * 0.06, ICON_RED);
        }
        SwIcon::MotorActuator => {
            painter.circle(p(0.50, 0.50), w * 0.30, ICON_BLUE_LIGHT, sb);
            painter.circle(p(0.50, 0.50), w * 0.11, Color32::WHITE, sb);
            painter.add(Shape::convex_polygon(vec![p(0.72, 0.22), p(0.88, 0.32), p(0.74, 0.40)], ICON_GREEN, Stroke::NONE));
        }
        SwIcon::SpringDamper => {
            let pts = vec![
                p(0.50, 0.12), p(0.50, 0.22), p(0.28, 0.32), p(0.72, 0.44),
                p(0.28, 0.56), p(0.72, 0.68), p(0.50, 0.78), p(0.50, 0.88),
            ];
            painter.add(Shape::line(pts, Stroke::new(1.5_f32, ICON_BLUE_DARK)));
        }
        SwIcon::KeyframeDiamond => {
            painter.add(Shape::convex_polygon(vec![p(0.50, 0.16), p(0.82, 0.50), p(0.50, 0.84), p(0.18, 0.50)], ICON_AMBER_LIGHT, Stroke::new(1.3_f32, ICON_AMBER)));
            painter.circle_filled(p(0.50, 0.50), w * 0.08, ICON_BLUE);
        }
        SwIcon::BenchmarkGauge => {
            painter.circle_stroke(p(0.50, 0.56), w * 0.32, sb);
            painter.line_segment([p(0.50, 0.56), p(0.70, 0.34)], Stroke::new(1.6_f32, ICON_RED));
            painter.circle_filled(p(0.50, 0.56), w * 0.07, ICON_BLUE_DARK);
        }
    }
}

/// Shared icon-only action surface with semantic name, focus, disabled state
/// and the two-level help. The original command handler owns validation.
pub fn action_button(ui:&mut Ui,icon:SwIcon,key:&str,enabled:bool,active:bool)->egui::Response{
    ui.add_enabled_ui(enabled,|ui|icon_control(ui,icon,key,Vec2::new(30.,27.),18.,active,false)).inner
}
pub fn action_button_target(ui:&mut Ui,icon:SwIcon,key:&str,target:&str,legacy_alias:&str,enabled:bool,active:bool)->egui::Response{
    ui.add_enabled_ui(enabled,|ui|{
        let resp=icon_control_raw(ui,icon,Vec2::new(30.,27.),18.,active,false);
        crate::action_help::attach_target(ui,resp,key,Some(target),Some(legacy_alias))
    }).inner
}
fn icon_control(ui:&mut Ui,icon:SwIcon,key:&str,desired:Vec2,size:f32,active:bool,flyout:bool)->egui::Response{
    let resp=icon_control_raw(ui,icon,desired,size,active,flyout);
    crate::action_help::attach(ui,resp,key)
}
fn icon_control_raw(ui:&mut Ui,icon:SwIcon,desired:Vec2,size:f32,active:bool,flyout:bool)->egui::Response{
    let (rect,resp)=ui.allocate_exact_size(desired,Sense::click());
    if active||resp.hovered()||resp.has_focus(){
        let fill=if active{Color32::from_rgb(204,228,250)}else{Color32::from_rgb(225,239,252)};
        let stroke=Stroke::new(if resp.has_focus(){1.8_f32}else{1.0_f32},Color32::from_rgb(97,155,213));
        ui.painter().rect(rect,Rounding::same(3.),fill,stroke);
    }else if !resp.enabled(){ui.painter().rect_stroke(rect,Rounding::same(3.),Stroke::new(1.0_f32,ICON_GREY_LIGHT));}
    let center=rect.center()-Vec2::new(if flyout{3.}else{0.},0.);
    paint_icon(ui.painter(),Rect::from_center_size(center,Vec2::splat(size)),icon);
    if flyout{
        let at=Pos2::new(rect.right()-5.,rect.center().y+6.);
        ui.painter().add(Shape::convex_polygon(vec![at+Vec2::new(-3.,-2.),at+Vec2::new(3.,-2.),at+Vec2::new(0.,2.)],ICON_GREY,Stroke::NONE));
    }
    resp
}
/// Covered Ribbon actions use only a vector icon. Unreviewed modules keep
/// their original labels until their specific command-help batch is complete.
pub fn sw_ribbon_btn(ui:&mut Ui,icon:SwIcon,key:&str,active:bool)->egui::Response{
    let label=super::localize::tr(ui.ctx(),key);
    if crate::action_help::lookup(key,false).is_some(){
        let resp=icon_control(ui,icon,key,Vec2::new(42.,42.),27.,active,false);
        #[cfg(test)]
        if ui.is_enabled()&&ui.clip_rect().contains(resp.rect.center()){super::toolbar_tests::record_button(label,resp.rect.center(),resp.clicked());}
        return resp;
    }
    let width=if super::localize::english(ui.ctx()){(label.chars().count() as f32*5.5+12.).max(56.)}else{56.};
    let (rect,resp)=ui.allocate_exact_size(Vec2::new(width,52.),Sense::click());
    #[cfg(test)] if ui.is_enabled()&&ui.clip_rect().contains(rect.center()){super::toolbar_tests::record_button(label,rect.center(),resp.clicked());}
    if active||resp.hovered(){ui.painter().rect(rect,Rounding::same(2.),Color32::from_rgb(225,239,252),Stroke::new(1_f32,Color32::from_rgb(122,178,232)));}
    paint_icon(ui.painter(),Rect::from_center_size(Pos2::new(rect.center().x,rect.top()+17.),Vec2::splat(23.)),icon);
    ui.painter().text(Pos2::new(rect.center().x,rect.bottom()-10.),egui::Align2::CENTER_CENTER,label,egui::FontId::proportional(10.),Color32::from_rgb(32,36,42));
    crate::action_help::attach(ui,resp,key)
}
/// Model feature ribbon has many icon-only operations. Preserve a 27px icon
/// and 42px height while reducing horizontal button padding by 3px each side.
pub fn sw_model_ribbon_btn(ui:&mut Ui,icon:SwIcon,key:&str,active:bool)->egui::Response{
    if crate::action_help::lookup(key,false).is_none(){return sw_ribbon_btn(ui,icon,key,active);}
    let resp=icon_control(ui,icon,key,Vec2::new(36.,42.),27.,active,false);
    #[cfg(test)] if ui.is_enabled()&&ui.clip_rect().contains(resp.rect.center()){super::toolbar_tests::record_button(super::localize::tr(ui.ctx(),key),resp.rect.center(),resp.clicked());}
    resp
}
pub fn sw_ribbon_flyout_btn(ui:&mut Ui,id_salt:&str,icon:SwIcon,key:&str,active:bool,force_open:bool,add_contents:impl FnOnce(&mut Ui)){
    let popup_id=ui.make_persistent_id(id_salt);
    if force_open{ui.memory_mut(|m|m.open_popup(popup_id));}
    let open=ui.memory(|m|m.is_popup_open(popup_id));
    let label=super::localize::tr(ui.ctx(),key);
    let resp=if crate::action_help::lookup(key,false).is_some(){
        icon_control(ui,icon,key,Vec2::new(46.,42.),26.,active||open,true)
    }else{
        let width=if super::localize::english(ui.ctx()){(label.chars().count() as f32*5.5+18.).max(60.)}else{60.};
        let (r,resp)=ui.allocate_exact_size(Vec2::new(width,52.),Sense::click());
        if active||open||resp.hovered(){ui.painter().rect(r,Rounding::same(2.),Color32::from_rgb(225,239,252),Stroke::new(1_f32,Color32::from_rgb(122,178,232)));}
        paint_icon(ui.painter(),Rect::from_center_size(Pos2::new(r.center().x,r.top()+17.),Vec2::splat(23.)),icon);
        ui.painter().text(Pos2::new(r.center().x-3.,r.bottom()-10.),egui::Align2::CENTER_CENTER,label,egui::FontId::proportional(10.),Color32::from_rgb(32,36,42));
        let at=Pos2::new(r.right()-6.,r.bottom()-11.);
        ui.painter().add(Shape::convex_polygon(vec![at+Vec2::new(-3.,-2.),at+Vec2::new(3.,-2.),at+Vec2::new(0.,2.)],ICON_GREY,Stroke::NONE));
        crate::action_help::attach(ui,resp,key)
    };
    #[cfg(test)] if ui.is_enabled()&&ui.clip_rect().contains(resp.rect.center()){super::toolbar_tests::record_button(label,resp.rect.center(),resp.clicked());}
    if resp.clicked(){ui.memory_mut(|m|m.toggle_popup(popup_id));}
    egui::popup_below_widget(ui,popup_id,&resp,egui::PopupCloseBehavior::CloseOnClick,|ui|{ui.set_min_width(188.);add_contents(ui);});
}
/// Compact icon controls shared by top bar, viewport HUD, panes and status.
pub fn sw_icon_btn(ui:&mut Ui,icon:SwIcon,size:f32,active:bool,tip:&str)->egui::Response{
    icon_control(ui,icon,tip,Vec2::new(size+8.,size+6.),size,active,false)
}
