use super::*;
use std::f32::consts::FRAC_PI_2;

type Direction = [i8; 3];

fn basis(yaw: f32, pitch: f32) -> [Vec2; 3] {
    let (s, c) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    [
        Vec2::new(c, -s * sp),
        Vec2::new(-s, -c * sp),
        Vec2::new(0., -cp),
    ]
}

fn eye(yaw: f32, pitch: f32) -> [f32; 3] {
    [
        -yaw.sin() * pitch.cos(),
        -yaw.cos() * pitch.cos(),
        pitch.sin(),
    ]
}

fn angles([x, y, z]: Direction) -> (f32, f32) {
    let (x, y, z) = (x as f32, y as f32, z as f32);
    (
        if x == 0. && y == 0. {
            0.
        } else {
            (-x).atan2(-y)
        },
        z.atan2(x.hypot(y)),
    )
}

fn label(d: Direction) -> String {
    let mut name = String::new();
    for (n, pair) in d
        .into_iter()
        .zip([["左", "右"], ["前", "后"], ["底", "顶"]])
    {
        if n != 0 {
            name.push_str(pair[(n > 0) as usize]);
        }
    }
    name
}

fn display_direction(ctx:&egui::Context,d:Direction)->String{if !crate::localize::english(ctx){return label(d)}let names=[["Left","Right"],["Front","Back"],["Bottom","Top"]];d.into_iter().zip(names).filter_map(|(n,p)|(n!=0).then_some(p[(n>0) as usize])).collect::<Vec<_>>().join("-")}

struct Patch {
    points: [Pos2; 4],
    dir: Direction,
    axis: usize,
    weight: f32,
}

fn patches(center: Pos2, r: f32, yaw: f32, pitch: f32) -> Vec<Patch> {
    let b = basis(yaw, pitch);
    let mut out = Vec::with_capacity(27);
    let bounds = [-1., -0.60, 0.60, 1.];
    for (k, n) in eye(yaw, pitch).into_iter().enumerate() {
        if n.abs() < 0.0001 {
            continue;
        }
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        let point = |i: usize, j: usize| {
            center + (b[k] * n.signum() + b[u] * bounds[i] + b[v] * bounds[j]) * r
        };
        for i in 0..3 {
            for j in 0..3 {
                let mut dir = [0; 3];
                dir[k] = n.signum() as i8;
                dir[u] = i as i8 - 1;
                dir[v] = j as i8 - 1;
                out.push(Patch {
                    points: [
                        point(i, j),
                        point(i + 1, j),
                        point(i + 1, j + 1),
                        point(i, j + 1),
                    ],
                    dir,
                    axis: k,
                    weight: n.abs(),
                });
            }
        }
    }
    out
}

fn pick(parts: &[Patch], p: Pos2) -> Option<Direction> {
    parts
        .iter()
        .find(|f| {
            let [a, b, _, d] = f.points;
            let (x, y, t) = (b - a, d - a, p - a);
            let cross = |v: Vec2, w: Vec2| v.x * w.y - v.y * w.x;
            let det = cross(x, y);
            let inside = |n: f32| (-0.0001..=1.0001).contains(&n);
            inside(cross(t, y) / det) && inside(cross(x, t) / det)
        })
        .map(|f| f.dir)
}

impl ViewportState {
    pub fn orient(&mut self, dir: Direction) {
        self.turn = Some(angles(dir));
        if !self.smooth {
            self.advance_turn(1.);
        }
        self.mode = ViewportMode::Single3D;
        self.context_menu_entity = None;
    }

    pub(super) fn advance_turn(&mut self, dt: f32) -> bool {
        let Some((yaw, pitch)) = self.turn else {
            return false;
        };
        let delta = yaw - self.yaw;
        let dy = delta.sin().atan2(delta.cos());
        let dp = pitch - self.pitch;
        let t = 1. - (-18. * dt).exp();
        self.yaw += dy * t;
        self.pitch += dp * t;
        self.fit_next = true;
        if !self.smooth || (dy.abs() + dp.abs()) * (1. - t) < 0.001 {
            self.turn = None;
            self.yaw = yaw;
            self.pitch = pitch;
        }
        true
    }

    fn reverse(&mut self) {
        self.turn = Some((self.yaw + std::f32::consts::PI, -self.pitch));
        self.mode = ViewportMode::Single3D;
        self.fit_next = true;
        self.context_menu_entity = None;
    }

    pub(super) fn project_offset(&self, p: [f32; 3]) -> Vec2 {
        let b = basis(self.yaw, self.pitch);
        (b[0] * p[0] + b[1] * p[1] + b[2] * p[2]) * self.zoom
    }

    pub(super) fn orbit(&mut self, delta: Vec2, pivot: [f32; 3]) {
        self.turn = None;
        let before = self.project_offset(pivot);
        self.yaw += delta.x * 0.009;
        self.pitch = (self.pitch + delta.y * 0.009).clamp(-FRAC_PI_2, FRAC_PI_2);
        self.pan += before - self.project_offset(pivot);
    }

    pub(super) fn zoom_at(&mut self, anchor: Vec2, factor: f32) {
        let zoom = (self.zoom * factor).clamp(0.0001, 5.);
        self.pan = anchor - (anchor - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    pub(super) fn fit(&mut self, rect: Rect, bounds: Rect) {
        self.fit_next = false;
        if !bounds.is_positive() {
            return;
        }
        let free = Vec2::new(
            (rect.width() - 64.).max(60.),
            (rect.height() - 100.).max(60.),
        );
        let f = (free.x / bounds.width()).min(free.y / bounds.height()) * 0.93;
        let old = self.zoom;
        self.zoom = (old * f).clamp(0.0001, 5.);
        self.pan =
            (rect.center() + self.pan - bounds.center()) * (self.zoom / old) + Vec2::new(0., 12.);
    }
}

pub(super) fn cube(ui: &mut Ui, area: Rect, vp: &mut ViewportState, pivot: [f32; 3]) -> Rect {
    if vp.mode == ViewportMode::Drawing2D {
        return Rect::NOTHING;
    }
    let size = if area.width() < 480. { 104. } else { 138. };
    let rect = Rect::from_min_size(
        Pos2::new(area.right() - size - 6., area.top() + 38.),
        Vec2::splat(size),
    );
    let center = rect.center();
    let response = ui.interact(
        rect,
        ui.id().with("orientation-cube"),
        Sense::click_and_drag(),
    );
    if response.dragged() {
        vp.mode = ViewportMode::Single3D;
        vp.orbit(response.drag_delta(), pivot);
    }
    let parts = patches(center, size * 0.202, vp.yaw, vp.pitch);
    let hover = response.hover_pos().and_then(|p| pick(&parts, p));
    let painter = ui.painter_at(rect);
    let b = basis(vp.yaw, vp.pitch);
    for (i, (name, color)) in [
        ("X", Color32::from_rgb(204, 55, 49)),
        ("Y", Color32::from_rgb(24, 139, 82)),
        ("Z", SW_BLUE),
    ]
    .into_iter()
    .enumerate()
    {
        if b[i].length() > 0.22 {
            let axis = b[i].normalized();
            painter.arrow(center, axis * size * 0.406, Stroke::new(1.7_f32, color));
            painter.text(
                center + axis * size * 0.46,
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(11.),
                color,
            );
        }
    }
    let ink = Color32::from_rgb(40, 64, 88);
    for f in &parts {
        let middle = f.dir.iter().filter(|&&n| n != 0).count() == 1;
        let fill = if hover == Some(f.dir) {
            Color32::from_rgb(107, 195, 255)
        } else {
            [
                Color32::from_rgb(172, 195, 216),
                Color32::from_rgb(216, 231, 245),
                Color32::from_rgb(247, 251, 255),
            ][f.axis]
        };
        painter.add(Shape::convex_polygon(
            f.points.to_vec(),
            fill,
            Stroke::new(0.65_f32, Color32::from_rgb(111, 139, 164)),
        ));
        if middle && f.weight > 0.31 {
            painter.text(
                f.points[0] + (f.points[2] - f.points[0]) * 0.5,
                Align2::CENTER_CENTER,
                display_direction(ui.ctx(),f.dir),
                FontId::proportional(if crate::localize::english(ui.ctx()){if f.weight>0.54{9.5}else{7.5}}else if f.weight > 0.54 { 13. } else { 10. }),
                ink,
            );
        }
    }
    let home = rect.left_top() + Vec2::splat(11.);
    let at_home = response.hover_pos().is_some_and(|p| p.distance(home) < 12.);
    painter.circle_filled(
        home,
        10.,
        if at_home {
            SW_BLUE
        } else {
            Color32::from_white_alpha(210)
        },
    );
    let pen = Stroke::new(1.6_f32, if at_home { Color32::WHITE } else { ink });
    painter.add(Shape::line(
        [
            (-6., 0.),
            (0., -5.),
            (6., 0.),
            (4., 0.),
            (4., 5.),
            (-4., 5.),
            (-4., 0.),
            (-6., 0.),
        ]
        .map(|(x, y)| home + Vec2::new(x, y))
        .to_vec(),
        pen,
    ));
    if response.clicked() {
        if at_home {
            vp.mode = ViewportMode::Single3D;
            vp.reset_home();
        } else if let Some(d) = hover {
            vp.orient(d);
        }
        ui.ctx().request_repaint();
    }
    if response.secondary_clicked() {
        vp.reverse();
        ui.ctx().request_repaint();
        vp.fit_next = true;
        vp.mode = ViewportMode::Single3D;
    }
    let tip = if at_home {
        crate::localize::tr(ui.ctx(),"等轴测全图 · F6").to_owned()
    } else if let Some(d) = hover {
        if crate::localize::english(ui.ctx()){format!("{} view · drag to orbit · right-click reverse",display_direction(ui.ctx(),d))}else{format!("{}视图 · 拖动旋转 · 右键反向",label(d))}
    } else {
        crate::localize::tr(ui.ctx(),"拖动旋转 · 右键反向").into()
    };
    response
        .on_hover_cursor(if hover.is_some() || at_home {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Grab
        })
        .on_hover_text(tip);
    rect
}

impl ViewportState {
    pub fn end_rectangle(&mut self) {
        self.line = false;
        self.first_corner = None;
        self.rectangle_centered = None;
        self.confirm_corner_override = None;
    }

    fn on_plane(&self, p: Pos2, rect: Rect) -> Option<Pos2> {
        let (s, c) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        if sp.abs() < 0.04 {
            return None;
        }
        let delta = (p - rect.center() - self.pan) / self.zoom;
        let y = (-delta.y + 1500. * cp) / sp;
        Some(Pos2::new(
            (8000. + delta.x * c + y * s).round(),
            (5000. - delta.x * s + y * c).round(),
        ))
    }

    pub(super) fn rectangle_input(
        &mut self,
        p: Pos2,
        rect: Rect,
        clicked: bool,
        painter: &egui::Painter,
    ) -> Option<[i64; 4]> {
        let centered = self.rectangle_centered?;
        let text = |hint: &str| {
            painter.text(
                Pos2::new(rect.center().x, rect.bottom() - 42.),
                Align2::CENTER_CENTER,
                crate::localize::tr_message(painter.ctx(),hint),
                FontId::proportional(13.),
                SW_BLUE,
            )
        };
        let Some(point) = self.on_plane(p, rect) else {
            text("当前视线平行草图面，请切换俯视图");
            return None;
        };
        let Some(start) = self.first_corner else {
            text(if self.line && !centered {
                "单击直线起点 · Esc 取消"
            } else if centered {
                "单击中心点 · Esc 取消"
            } else {
                "单击第一个角点 · Esc 取消"
            });
            if clicked {
                self.first_corner = Some(point);
            }
            return None;
        };
        let a = if centered {
            start + (start - point)
        } else {
            start
        };
        let bounds = Rect::from_two_pos(a, point);
        let screen = |pt: Pos2| {
            rect.center() + self.pan + self.project_offset([pt.x - 8000., pt.y - 5000., -1500.])
        };
        if self.line {
            painter.line_segment([screen(a), screen(point)], Stroke::new(2.0_f32, SW_BLUE));
            painter.circle_filled(screen(a), 3., SW_BLUE);
            text(&format!(
                "长度 {:.1} mm · 单击终点完成 · Esc 取消",
                point.distance(a)
            ));
            if clicked && a != point {
                self.end_rectangle();
                return Some([a.x as i64, a.y as i64, point.x as i64, point.y as i64]);
            }
            return None;
        }
        let corners = [
            bounds.left_top(),
            bounds.right_top(),
            bounds.right_bottom(),
            bounds.left_bottom(),
        ]
        .map(screen);
        painter.add(Shape::convex_polygon(
            corners.to_vec(),
            Color32::from_rgba_unmultiplied(25, 139, 252, 42),
            Stroke::new(1.7_f32, SW_BLUE),
        ));
        painter.circle_filled(screen(start), 3.5, SW_BLUE);
        let valid = bounds.width() >= 100. && bounds.height() >= 100.;
        text(&format!(
            "{} × {} mm  ·  {}",
            bounds.width(),
            bounds.height(),
            if valid {
                crate::localize::tr(painter.ctx(),"单击完成轮廓 · Esc 取消")
            } else {
                crate::localize::tr(painter.ctx(),"长宽至少 100 mm")
            }
        ));
        if clicked && valid {
            self.end_rectangle();
            return Some([
                bounds.left() as i64,
                bounds.top() as i64,
                bounds.width() as i64,
                bounds.height() as i64,
            ]);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_directions_are_clickable_and_match_camera() {
        let mut dirs = HashSet::new();
        for x in [-1, 1] {
            for y in [-1, 1] {
                for z in [-1, 1] {
                    let (yaw, pitch) = angles([x, y, z]);
                    let parts = patches(Pos2::ZERO, 30., yaw, pitch);
                    for f in &parts {
                        let p = f.points[0] + (f.points[2] - f.points[0]) * 0.5;
                        assert_eq!(pick(&parts, p), Some(f.dir));
                        dirs.insert(f.dir);
                        let (yaw, pitch) = angles(f.dir);
                        let n = f.dir.iter().filter(|&&c| c != 0).count() as f32;
                        for (a, b) in eye(yaw, pitch).into_iter().zip(f.dir) {
                            assert!((a - b as f32 / n.sqrt()).abs() < 1e-5);
                        }
                    }
                }
            }
        }
        assert_eq!(dirs.len(), 26);
    }
    #[test]
    fn cursor_zoom_orbit_and_sketch_projection_are_consistent() {
        let mut v = ViewportState::default();
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 620.));
        let pt = [-1200., 3400., -1500.];
        let anchor = v.pan + v.project_offset(pt);
        v.zoom_at(anchor, 1.6);
        v.orbit(Vec2::new(12., 7.), pt);
        assert!((anchor - v.pan - v.project_offset(pt)).length() < 0.001);
        assert_eq!(
            v.on_plane(r.center() + anchor, r),
            Some(Pos2::new(6800., 8400.))
        );
        let start = v.pitch;
        v.orient([0, -1, 0]);
        assert!(v.advance_turn(0.016));
        assert!(v.pitch.abs() < start.abs() && v.pitch.abs() > 0.);
        for _ in 0..60 {
            v.advance_turn(0.016);
        }
        assert!(v.turn.is_none());
        assert!(v.on_plane(r.center(), r).is_none());
    }
}
