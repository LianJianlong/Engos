#![deny(clippy::float_arithmetic)]

//! Exact Zero-Float Physical Dimensions, Coordinates, and Bounding Volumes.
//!
//! All linear physical dimensions are stored as exact signed 128-bit integer nanometers (`i128`).
//! Range: +/- 1.7e29 meters with 1 nm resolution — completely eliminating IEEE-754 drift
//! and kilometer-scale geospatial jitter.

use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Exact constant PI to 28 decimal digits (full `rust_decimal::Decimal` precision).
pub const EXACT_PI: Decimal = dec!(3.1415926535897932384626433833);

pub const NM_PER_UM: i128 = 1_000;
pub const NM_PER_MM: i128 = 1_000_000;
pub const NM_PER_CM: i128 = 10_000_000;
pub const NM_PER_M: i128 = 1_000_000_000;

#[derive(Debug, Error)]
pub enum FixedMathError {
    #[error("fixed-point arithmetic overflow")]
    Overflow,
    #[error("dimension must be positive, got {0} nm")]
    NonPositiveDimension(i128),
    #[error("invalid decimal physical value: {0}")]
    InvalidDecimal(String),
}

/// Exact linear length stored in integer nanometers (1 mm = 1,000,000 nm).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct FixedLength(pub i128);

impl FixedLength {
    pub const ZERO: Self = Self(0);

    #[inline]
    pub const fn from_nm(nm: i128) -> Self {
        Self(nm)
    }

    #[inline]
    pub const fn from_um(um: i128) -> Self {
        Self(um * NM_PER_UM)
    }

    #[inline]
    pub const fn from_mm(mm: i128) -> Self {
        Self(mm * NM_PER_MM)
    }

    #[inline]
    pub const fn from_m(m: i128) -> Self {
        Self(m * NM_PER_M)
    }

    /// Exact conversion from a Decimal millimeter value (rounded Half-Up to nearest nanometer).
    pub fn from_decimal_mm(mm: Decimal) -> Result<Self, FixedMathError> {
        let nm_dec = (mm * Decimal::from(NM_PER_MM))
            .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        nm_dec
            .to_i128()
            .map(Self)
            .ok_or_else(|| FixedMathError::InvalidDecimal(mm.to_string()))
    }

    /// Exact conversion from a Decimal meter value (rounded Half-Up to nearest nanometer).
    pub fn from_decimal_m(m: Decimal) -> Result<Self, FixedMathError> {
        let nm_dec = (m * Decimal::from(NM_PER_M))
            .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        nm_dec
            .to_i128()
            .map(Self)
            .ok_or_else(|| FixedMathError::InvalidDecimal(m.to_string()))
    }

    #[inline]
    pub const fn as_nm(self) -> i128 {
        self.0
    }

    pub fn to_decimal_mm(self) -> Decimal {
        Decimal::from_i128_with_scale(self.0, 6).normalize()
    }

    pub fn to_decimal_m(self) -> Decimal {
        Decimal::from_i128_with_scale(self.0, 9).normalize()
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, FixedMathError> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(FixedMathError::Overflow)
    }

    pub fn checked_sub(self, rhs: Self) -> Result<Self, FixedMathError> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or(FixedMathError::Overflow)
    }

    pub fn checked_mul_int(self, factor: i128) -> Result<Self, FixedMathError> {
        self.0
            .checked_mul(factor)
            .map(Self)
            .ok_or(FixedMathError::Overflow)
    }

    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    pub fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    pub fn min(self, other: Self) -> Self {
        Self(self.0.min(other.0))
    }
}

/// Exact 3D point in integer nanometers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct FixedPoint3D {
    pub x: FixedLength,
    pub y: FixedLength,
    pub z: FixedLength,
}

impl FixedPoint3D {
    pub const ORIGIN: Self = Self {
        x: FixedLength::ZERO,
        y: FixedLength::ZERO,
        z: FixedLength::ZERO,
    };

    pub const fn from_mm(x_mm: i128, y_mm: i128, z_mm: i128) -> Self {
        Self {
            x: FixedLength::from_mm(x_mm),
            y: FixedLength::from_mm(y_mm),
            z: FixedLength::from_mm(z_mm),
        }
    }

    pub fn translate(&self, dx: FixedLength, dy: FixedLength, dz: FixedLength) -> Result<Self, FixedMathError> {
        Ok(Self {
            x: self.x.checked_add(dx)?,
            y: self.y.checked_add(dy)?,
            z: self.z.checked_add(dz)?,
        })
    }

    /// Exact local-origin subtraction in `i128` nm space (eliminates km-scale jitter).
    pub fn relative_to(&self, origin: &FixedPoint3D) -> Result<Self, FixedMathError> {
        Ok(Self {
            x: self.x.checked_sub(origin.x)?,
            y: self.y.checked_sub(origin.y)?,
            z: self.z.checked_sub(origin.z)?,
        })
    }
}

/// Geospatial / Project World Origin stored in exact integer nanometers (supports km-scale civil/BIM sites).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldOrigin {
    pub crs_code: String, // e.g. "EPSG:32638" (UTM / Saudi Arabia) or "LOCAL"
    pub easting: FixedLength,
    pub northing: FixedLength,
    pub elevation: FixedLength,
}

impl Default for WorldOrigin {
    fn default() -> Self {
        Self {
            crs_code: "LOCAL-EXACT-NM".to_string(),
            easting: FixedLength::ZERO,
            northing: FixedLength::ZERO,
            elevation: FixedLength::ZERO,
        }
    }
}

impl WorldOrigin {
    pub fn as_point(&self) -> FixedPoint3D {
        FixedPoint3D {
            x: self.easting,
            y: self.northing,
            z: self.elevation,
        }
    }
}

/// Exact 3D Axis-Aligned Bounding Box in integer nanometers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExactBBox3D {
    pub min: FixedPoint3D,
    pub max: FixedPoint3D,
}

impl ExactBBox3D {
    pub fn from_origin_and_dims(origin: FixedPoint3D, dims: ExactDimension3D) -> Result<Self, FixedMathError> {
        let max = origin.translate(dims.length, dims.width, dims.height)?;
        Ok(Self {
            min: FixedPoint3D {
                x: origin.x.min(max.x),
                y: origin.y.min(max.y),
                z: origin.z.min(max.z),
            },
            max: FixedPoint3D {
                x: origin.x.max(max.x),
                y: origin.y.max(max.y),
                z: origin.z.max(max.z),
            },
        })
    }

    pub fn size_x(&self) -> FixedLength {
        FixedLength(self.max.x.0 - self.min.x.0)
    }

    pub fn size_y(&self) -> FixedLength {
        FixedLength(self.max.y.0 - self.min.y.0)
    }

    pub fn size_z(&self) -> FixedLength {
        FixedLength(self.max.z.0 - self.min.z.0)
    }

    /// Exact strict overlap check (touching faces with 0 penetration do NOT clash).
    pub fn intersects_strict(&self, other: &Self) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
            && self.min.z < other.max.z
            && self.max.z > other.min.z
    }

    /// Exact intersection box if strict overlap exists.
    pub fn intersection(&self, other: &Self) -> Option<Self> {
        if !self.intersects_strict(other) {
            return None;
        }
        Some(Self {
            min: FixedPoint3D {
                x: self.min.x.max(other.min.x),
                y: self.min.y.max(other.min.y),
                z: self.min.z.max(other.min.z),
            },
            max: FixedPoint3D {
                x: self.max.x.min(other.max.x),
                y: self.max.y.min(other.max.y),
                z: self.max.z.min(other.max.z),
            },
        })
    }

    /// Exact axis-wise minimum gap (0 if overlapping or touching).
    pub fn axis_gap(&self, other: &Self) -> (FixedLength, FixedLength, FixedLength) {
        let gx = if self.max.x < other.min.x {
            FixedLength(other.min.x.0 - self.max.x.0)
        } else if other.max.x < self.min.x {
            FixedLength(self.min.x.0 - other.max.x.0)
        } else {
            FixedLength::ZERO
        };
        let gy = if self.max.y < other.min.y {
            FixedLength(other.min.y.0 - self.max.y.0)
        } else if other.max.y < self.min.y {
            FixedLength(self.min.y.0 - other.max.y.0)
        } else {
            FixedLength::ZERO
        };
        let gz = if self.max.z < other.min.z {
            FixedLength(other.min.z.0 - self.max.z.0)
        } else if other.max.z < self.min.z {
            FixedLength(self.min.z.0 - other.max.z.0)
        } else {
            FixedLength::ZERO
        };
        (gx, gy, gz)
    }

    /// Exact bounding box volume in square-to-cubic Decimal meters.
    pub fn volume_m3(&self) -> Decimal {
        let lx = self.size_x().to_decimal_m();
        let ly = self.size_y().to_decimal_m();
        let lz = self.size_z().to_decimal_m();
        (lx * ly * lz).round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: FixedPoint3D {
                x: self.min.x.min(other.min.x),
                y: self.min.y.min(other.min.y),
                z: self.min.z.min(other.min.z),
            },
            max: FixedPoint3D {
                x: self.max.x.max(other.max.x),
                y: self.max.y.max(other.max.y),
                z: self.max.z.max(other.max.z),
            },
        }
    }
}

/// Exact 3D orthogonal dimensions in integer nanometers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExactDimension3D {
    pub length: FixedLength,
    pub width: FixedLength,
    pub height: FixedLength,
}

impl ExactDimension3D {
    pub const fn from_mm(l_mm: i128, w_mm: i128, h_mm: i128) -> Self {
        Self {
            length: FixedLength::from_mm(l_mm),
            width: FixedLength::from_mm(w_mm),
            height: FixedLength::from_mm(h_mm),
        }
    }

    pub fn volume_m3(&self) -> Decimal {
        (self.length.to_decimal_m() * self.width.to_decimal_m() * self.height.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    pub fn footprint_area_m2(&self) -> Decimal {
        (self.length.to_decimal_m() * self.width.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    pub fn elevation_area_m2(&self) -> Decimal {
        (self.length.to_decimal_m() * self.height.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    /// Total external surface area: 2*(LW + LH + WH).
    pub fn surface_area_m2(&self) -> Decimal {
        let l = self.length.to_decimal_m();
        let w = self.width.to_decimal_m();
        let h = self.height.to_decimal_m();
        (Decimal::from(2) * (l * w + l * h + w * h))
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    /// Lateral formwork contact area for columns/beams/walls: 2*(L + W)*H.
    pub fn lateral_area_m2(&self) -> Decimal {
        let l = self.length.to_decimal_m();
        let w = self.width.to_decimal_m();
        let h = self.height.to_decimal_m();
        (Decimal::from(2) * (l + w) * h)
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }
}

/// Explicit through-opening direction relative to native host axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningOrientation {
    /// Rectangular X/Z face, fully through Y thickness.
    WallXzThroughY,
    /// Rectangular X/Y face, fully through Z thickness.
    SlabXyThroughZ,
}
/// Exact opening / cutout on a wall or slab (stored in integer nm).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExactOpening {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub orientation:Option<OpeningOrientation>,
    pub id: String,
    pub label: String,
    pub width: FixedLength,
    pub height: FixedLength,
    pub offset_x: FixedLength,
    pub sill_height: FixedLength,
}

impl ExactOpening {
    pub fn area_m2(&self) -> Decimal {
        (self.width.to_decimal_m() * self.height.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }
}

/// Exact cylindrical / pipe geometry (solid or hollow) computed purely in Decimal with EXACT_PI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExactCylinder {
    pub outer_diameter: FixedLength,
    pub wall_thickness: FixedLength, // 0 or >= outer_diameter/2 means solid cylinder
    pub length: FixedLength,
}

impl ExactCylinder {
    pub fn outer_radius_m(&self) -> Decimal {
        self.outer_diameter.to_decimal_m() / Decimal::from(2)
    }

    pub fn inner_radius_m(&self) -> Decimal {
        let r_out = self.outer_radius_m();
        let t = self.wall_thickness.to_decimal_m();
        if t <= Decimal::ZERO || t >= r_out {
            Decimal::ZERO
        } else {
            r_out - t
        }
    }

    /// Cross-sectional material area in m2 (exact Decimal).
    pub fn cross_section_area_m2(&self) -> Decimal {
        let r_out = self.outer_radius_m();
        let r_in = self.inner_radius_m();
        (EXACT_PI * (r_out * r_out - r_in * r_in))
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    /// Solid material volume in m3 (exact Decimal).
    pub fn volume_m3(&self) -> Decimal {
        (self.cross_section_area_m2() * self.length.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }

    /// Outer cylindrical surface area (for insulation/coating QTO) in m2.
    pub fn outer_surface_area_m2(&self) -> Decimal {
        (EXACT_PI * self.outer_diameter.to_decimal_m() * self.length.to_decimal_m())
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
    }
}

/// Exact analytical measures extracted for QTO / Costing / FEA (zero floats).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExactMeasures {
    pub length_m: Decimal,
    pub width_m: Decimal,
    pub height_m: Decimal,
    pub gross_area_m2: Decimal,
    pub net_area_m2: Decimal,
    pub surface_area_m2: Decimal,
    pub formwork_area_m2: Decimal,
    pub gross_volume_m3: Decimal,
    pub net_volume_m3: Decimal,
    pub opening_deduction_m2: Decimal,
    pub opening_count: u32,
    pub count: Decimal,
}
