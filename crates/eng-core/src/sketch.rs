#![deny(clippy::float_arithmetic)]

//! Exact 2D Constrained Sketch Module (Zero-Float).
//! Uses integer nanometer points and exact shoelace formula for polygon area & perimeter.

use crate::fixed::FixedLength;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SketchPoint2D {
    pub x: FixedLength,
    pub y: FixedLength,
}

impl SketchPoint2D {
    pub const fn from_mm(x_mm: i128, y_mm: i128) -> Self {
        Self {
            x: FixedLength::from_mm(x_mm),
            y: FixedLength::from_mm(y_mm),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SketchConstraint {
    Horizontal { seg_index: usize },
    Vertical { seg_index: usize },
    DistanceMm { p1: usize, p2: usize, value_mm: Decimal },
    Coincident { p1: usize, p2: usize },
    ParametricWidth { param_name: String },
    ParametricDepth { param_name: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sketch2D {
    pub id: String,
    pub name: String,
    pub plane: String, // "XY", "XZ", "YZ", or Elevation level
    pub elevation: FixedLength,
    pub points: Vec<SketchPoint2D>,
    pub closed: bool,
    pub constraints: Vec<SketchConstraint>,
}

impl Sketch2D {
    pub fn rectangle(id: &str, name: &str, width_mm: i128, depth_mm: i128, elevation_mm: i128) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            plane: "XY".to_string(),
            elevation: FixedLength::from_mm(elevation_mm),
            points: vec![
                SketchPoint2D::from_mm(0, 0),
                SketchPoint2D::from_mm(width_mm, 0),
                SketchPoint2D::from_mm(width_mm, depth_mm),
                SketchPoint2D::from_mm(0, depth_mm),
            ],
            closed: true,
            constraints: vec![
                SketchConstraint::Horizontal { seg_index: 0 },
                SketchConstraint::Vertical { seg_index: 1 },
                SketchConstraint::Horizontal { seg_index: 2 },
                SketchConstraint::Vertical { seg_index: 3 },
            ],
        }
    }

    /// Map in-plane coordinates and the missing world-axis offset to WCS.
    /// Unknown planes are never silently flattened or guessed.
    pub fn world_point(&self,p:SketchPoint2D)->Option<[FixedLength;3]>{
        match self.plane.as_str(){"XY"=>Some([p.x,p.y,self.elevation]),"XZ"=>Some([p.x,self.elevation,p.y]),"YZ"=>Some([self.elevation,p.x,p.y]),_=>None}
    }

    /// Exact polygon area in square meters using the integer/Decimal shoelace formula (zero floats!).
    pub fn area_m2(&self) -> Decimal {
        if !self.closed || self.points.len() < 3 {
            return Decimal::ZERO;
        }
        let mut sum = Decimal::ZERO;
        let n = self.points.len();
        for i in 0..n {
            let p1 = self.points[i];
            let p2 = self.points[(i + 1) % n];
            let x1 = p1.x.to_decimal_m();
            let y1 = p1.y.to_decimal_m();
            let x2 = p2.x.to_decimal_m();
            let y2 = p2.y.to_decimal_m();
            sum += x1 * y2 - x2 * y1;
        }
        (sum.abs() / Decimal::from(2))
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    /// Exact extruded volume in m3 (zero floats!).
    pub fn extruded_volume_m3(&self, extrude_height: FixedLength) -> Decimal {
        (self.area_m2() * extrude_height.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    /// Exact Manhattan/orthogonal perimeter in meters using Decimal sqrt for diagonal edges.
    pub fn perimeter_m(&self) -> Decimal {
        if self.points.len() < 2 {
            return Decimal::ZERO;
        }
        let mut total = Decimal::ZERO;
        let segs = if self.closed {
            self.points.len()
        } else {
            self.points.len() - 1
        };
        for i in 0..segs {
            let p1 = self.points[i];
            let p2 = self.points[(i + 1) % self.points.len()];
            let dx = p2.x.to_decimal_m() - p1.x.to_decimal_m();
            let dy = p2.y.to_decimal_m() - p1.y.to_decimal_m();
            if dx.is_zero() {
                total += dy.abs();
            } else if dy.is_zero() {
                total += dx.abs();
            } else {
                let sq = dx * dx + dy * dy;
                total += sq.sqrt().unwrap_or(Decimal::ZERO);
            }
        }
        total.round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }
}
