use super::*;

type Point = [f32; 3];
#[derive(Clone, Copy, Debug)]
pub(super) struct Plane {
    pub axis: usize,
    pub angle: f32,
    pub depth: f32,
}
impl Plane {
    fn distance(self, p: Point) -> f32 {
        let (s, c) = self.angle.to_radians().sin_cos();
        c * p[self.axis] + s * p[(self.axis + 1) % 3] - self.depth
    }
    pub fn draw(
        self,
        vertices: [Point; 8],
        project: impl Fn(f32, f32, f32) -> (Pos2, f32),
        painter: &egui::Painter,
        color: Color32,
        edge: Stroke,
        wire: bool,
    ) -> Option<(Rect, f32)> {
        let mut cap = Vec::new();
        let mut faces = Vec::new();
        for (indices, shade) in [
            ([0, 1, 2, 3], 0.74),
            ([4, 5, 6, 7], 1.15),
            ([0, 1, 5, 4], 0.96),
            ([2, 3, 7, 6], 0.84),
            ([1, 2, 6, 5], 1.04),
            ([0, 3, 7, 4], 0.90),
        ] {
            let mut poly = vec![];
            for i in 0..4 {
                let a = vertices[indices[i]];
                let b = vertices[indices[(i + 1) % 4]];
                let (u, v) = (self.distance(a), self.distance(b));
                if u <= 0. {
                    poly.push(a);
                }
                if (u <= 0.) != (v <= 0.) {
                    let p = std::array::from_fn(|j| a[j] + (b[j] - a[j]) * u / (u - v));
                    poly.push(p);
                    if !cap
                        .iter()
                        .any(|q: &Point| (0..3).all(|j| (p[j] - q[j]).abs() < 0.01))
                    {
                        cap.push(p);
                    }
                }
            }
            if poly.len() >= 3 {
                faces.push((poly, shade_color(color, shade, color.a())));
            }
        }
        if cap.len() >= 3 {
            let center: Point =
                std::array::from_fn(|j| cap.iter().map(|p| p[j]).sum::<f32>() / cap.len() as f32);
            let (s, c) = self.angle.to_radians().sin_cos();
            let phase = |p: &Point| {
                let d = |k: usize| {
                    let j = (self.axis + k) % 3;
                    p[j] - center[j]
                };
                d(2).atan2(c * d(1) - s * d(0))
            };
            cap.sort_by(|a, b| phase(a).total_cmp(&phase(b)));
            faces.push((cap, Color32::from_rgb(234, 88, 12)));
        }
        let mut bounds = Rect::NOTHING;
        let mut projected = faces
            .into_iter()
            .map(|(poly, fill)| {
                let mut depth = 0.;
                let pts: Vec<_> = poly
                    .iter()
                    .map(|p| {
                        let (pt, d) = project(p[0], p[1], p[2]);
                        depth += d;
                        bounds.extend_with(pt);
                        pt
                    })
                    .collect();
                (depth / pts.len() as f32, pts, fill)
            })
            .collect::<Vec<_>>();
        projected.sort_by(|a, b| b.0.total_cmp(&a.0));
        let z = projected.last()?.0;
        for (_, points, fill) in projected {
            painter.add(Shape::convex_polygon(
                points,
                if wire { Color32::TRANSPARENT } else { fill },
                edge,
            ));
        }
        Some((bounds, z))
    }
}
#[test]
fn signed_distance_tracks_basis_and_rotation() {
    let mut plane = Plane {
        axis: 2,
        angle: 0.,
        depth: 5.,
    };
    assert_eq!(plane.distance([1., 0., 6.]), 1.);
    plane.angle = 90.;
    assert!((plane.distance([1., 0., 6.]) + 4.).abs() < 0.001);
    plane.axis = 0;
    plane.angle = 0.;
    assert_eq!(plane.distance([5., 0., 0.]), 0.);
}
