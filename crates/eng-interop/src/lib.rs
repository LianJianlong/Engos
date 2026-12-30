#![deny(clippy::float_arithmetic)]

//! Open-Format Interoperability Layer (Zero-Float):
//! - IFC 4.3 (`ISO-10303-21` STEP-Physical-File) Exporter with RIBA/Uniclass & NRM/CBS Psets
//! - STEP AP242 Solid Geometry Export via validated optional CAD adapter
//! - AutoCAD DXF (2D Plan & Sketch) Exporter & Parser
//! - SolidCraft `.sc.json` Command Script Exporter

use chrono::Utc;
use eng_bim::{EngineeringEntity, EntityCategory};
use eng_core::{ExactParamStore, FixedLength, Sketch2D, SolidCraftScript};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

mod ifc43;
pub use ifc43::{export_ifc43,validate_solid_export,IfcExport,GeometryEvidence};

/// AP242 requires the actual optional CAD solid adapter. Never synthesize a
/// PRODUCT-only STEP file and label it as geometric interchange.
pub fn export_step_ap242(_project_name:&str,_entities:&[EngineeringEntity])->Result<String,String>{
    Err("STEP AP242 实体导出需要已安装并实际执行的CAD几何扩展；未生成占位文件".into())
}

/// Exports 2D floorplan / sketch geometry to standard AutoCAD DXF (AC1009).
pub fn export_dxf_plan(entities: &[EngineeringEntity], sketches: &[Sketch2D]) -> String {
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
    for e in entities {
        let x1 = e.origin.x.to_decimal_mm();
        let y1 = e.origin.y.to_decimal_mm();
        let x2 = x1 + e.dims.length.to_decimal_mm();
        let y2 = y1 + e.dims.width.to_decimal_mm();
        let layer = e.category.as_str();
        let edges = [
            (x1, y1, x2, y1),
            (x2, y1, x2, y2),
            (x2, y2, x1, y2),
            (x1, y2, x1, y1),
        ];
        for (ax, ay, bx, by) in edges {
            dxf.push_str(&format!(
                "0\nLINE\n8\n{layer}\n10\n{ax}\n20\n{ay}\n30\n0\n11\n{bx}\n21\n{by}\n31\n0\n"
            ));
        }
        dxf.push_str(&format!(
            "0\nTEXT\n8\n{layer}\n10\n{x1}\n20\n{y1}\n40\n250\n1\n{} H={}mm\n",
            e.name,
            e.dims.height.to_decimal_mm()
        ));
    }
    for sk in sketches {
        for i in 0..if sk.closed { sk.points.len() } else { sk.points.len().saturating_sub(1) } {
            let p1 = sk.points[i];
            let p2 = sk.points[(i + 1) % sk.points.len()];
            dxf.push_str(&format!(
                "0\nLINE\n8\nSKETCH_{}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                sk.name,
                p1.x.to_decimal_mm(),
                p1.y.to_decimal_mm(),
                p2.x.to_decimal_mm(),
                p2.y.to_decimal_mm()
            ));
        }
    }
    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    dxf
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedDxfSegment {
    pub layer: String,
    pub x1_mm: Decimal,
    pub y1_mm: Decimal,
    pub x2_mm: Decimal,
    pub y2_mm: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedDxfText {
    pub layer: String,
    pub x_mm: Decimal,
    pub y_mm: Decimal,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedDxfDrawing {
    pub segments: Vec<ParsedDxfSegment>,
    pub texts: Vec<ParsedDxfText>,
}

/// Zero-float DXF parser reading LINE and TEXT entities directly into `Decimal` millimeters.
pub fn parse_dxf_2d(content: &str) -> ParsedDxfDrawing {
    let lines: Vec<&str> = content.lines().map(|l| l.trim()).collect();
    let mut out = ParsedDxfDrawing::default();
    let mut i = 0;
    while i + 1 < lines.len() {
        if lines[i] == "0" && lines[i + 1] == "LINE" {
            i += 2;
            let mut layer = "0".to_string();
            let (mut x1, mut y1, mut x2, mut y2) =
                (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
            while i + 1 < lines.len() && lines[i] != "0" {
                let code = lines[i];
                let val = lines[i + 1];
                match code {
                    "8" => layer = val.to_string(),
                    "10" => x1 = Decimal::from_str_exact(val).unwrap_or(Decimal::ZERO),
                    "20" => y1 = Decimal::from_str_exact(val).unwrap_or(Decimal::ZERO),
                    "11" => x2 = Decimal::from_str_exact(val).unwrap_or(Decimal::ZERO),
                    "21" => y2 = Decimal::from_str_exact(val).unwrap_or(Decimal::ZERO),
                    _ => {}
                }
                i += 2;
            }
            out.segments.push(ParsedDxfSegment {
                layer,
                x1_mm: x1,
                y1_mm: y1,
                x2_mm: x2,
                y2_mm: y2,
            });
        } else if lines[i] == "0" && lines[i + 1] == "TEXT" {
            i += 2;
            let mut layer = "0".to_string();
            let (mut x, mut y) = (Decimal::ZERO, Decimal::ZERO);
            let mut text = String::new();
            while i + 1 < lines.len() && lines[i] != "0" {
                let code = lines[i];
                let val = lines[i + 1];
                match code {
                    "8" => layer = val.to_string(),
                    "10" => x = Decimal::from_str_exact(val).unwrap_or(Decimal::ZERO),
                    "20" => y = Decimal::from_str_exact(val).unwrap_or(Decimal::ZERO),
                    "1" => text = val.to_string(),
                    _ => {}
                }
                i += 2;
            }
            out.texts.push(ParsedDxfText {
                layer,
                x_mm: x,
                y_mm: y,
                text,
            });
        } else {
            i += 1;
        }
    }
    out
}

/// Exports full SolidCraft upstream-compatible JSON command script.
pub fn export_solidcraft_script(params: &ExactParamStore, entities: &[EngineeringEntity]) -> SolidCraftScript {
    let mut script = SolidCraftScript::new();
    script.emit_parameters(params);
    for e in entities {
        script.emit_box_entity(&e.name, e.origin, e.dims);
    }
    script
}

/// Helper to round-trip verify DXF segment length in exact `FixedLength`.
pub fn dxf_segment_length_mm(seg: &ParsedDxfSegment) -> FixedLength {
    let dx = (seg.x2_mm - seg.x1_mm).abs();
    let dy = (seg.y2_mm - seg.y1_mm).abs();
    FixedLength::from_decimal_mm(dx.max(dy)).unwrap_or(FixedLength::ZERO)
}
