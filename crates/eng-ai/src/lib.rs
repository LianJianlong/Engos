#![deny(clippy::float_arithmetic)]

//! Phase 3 AI Engineering Copilot (MCP-Compatible) & 2D DXF -> Parametric 3D Reconstruction.
//!
//! Zero-float guarantees:
//! - Natural language dimension extraction converts directly into exact `FixedLength(i128 nm)`.
//! - 2D DXF vector segments are parsed directly in `Decimal` mm and reconstructed into editable
//!   parametric entities with atomic `(PBS + CBS)` tags and confidence metadata.

use eng_bim::{EngineeringEntity, EntityCategory, ParametricBindings, TimeConstraint};
use eng_core::{ExactCylinder, ExactDimension3D, FixedLength, FixedPoint3D, SolidCraftScript};
use eng_interop::parse_dxf_2d;
use eng_tags::{CbsTag, PbsTag, RibaStage, TagClassification};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Lists all EngCraft MCP tools exposed to external coding/engineering agents (Claude/Codex/Cursor).
pub fn list_mcp_tools() -> Vec<McpToolSpec> {
    vec![
        McpToolSpec {
            name: "eng.ai.model_from_prompt".into(),
            description: "Generate zero-float parametric 3D MEP/BIM entities with atomic RIBA PBS + NRM2 CBS tags from natural language.".into(),
            input_schema: json!({"type":"object","properties":{"prompt":{"type":"string"},"auto_commit":{"type":"boolean"}},"required":["prompt"]}),
        },
        McpToolSpec {
            name: "eng.ai.reconstruct_from_dxf".into(),
            description: "Parse 2D DXF vector drawing into editable parametric 3D entities with verification overlay.".into(),
            input_schema: json!({"type":"object","properties":{"dxf_content":{"type":"string"},"default_height_mm":{"type":"string"}},"required":["dxf_content"]}),
        },
        McpToolSpec {
            name: "eng.tags.assign_atomic_pair".into(),
            description: "Atomically assign BOTH PBS (RIBA/Uniclass) and CBS (NRM/BOQ) tags, or clear both to Draft.".into(),
            input_schema: json!({"type":"object","properties":{"entity_id":{"type":"string"},"template_id":{"type":"string"}},"required":["entity_id"]}),
        },
        McpToolSpec {
            name: "eng.cost.evaluate".into(),
            description: "Run exact Decimal QTO + pluggable standard BOQ costing (RICS NRM / GB50500 / US CSI).".into(),
            input_schema: json!({"type":"object","properties":{"standard_pack_id":{"type":"string"},"currency":{"type":"string"}}}),
        },
        McpToolSpec {
            name: "eng.sim.run".into(),
            description: "Execute Physical (FieldCraft), Chemical (OpenFOAM), or Electromagnetic (Elmer) simulation.".into(),
            input_schema: json!({"type":"object","properties":{"entity_id":{"type":"string"},"domain":{"type":"string"},"load_param":{"type":"string"}},"required":["entity_id","domain"]}),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelingPlan {
    pub prompt: String,
    pub detected_intent: String,
    pub confidence_pct: u8,
    pub generated_entities: Vec<EngineeringEntity>,
    pub solidcraft_commands: SolidCraftScript,
    pub explanation: String,
}

/// Extracts exact Decimal numbers with unit hints (`m`, `米`, `mm`, `毫米`) from a CN/EN prompt.
fn extract_dimensions_mm(prompt: &str) -> Vec<Decimal> {
    let mut vals = Vec::new();
    let chars: Vec<char> = prompt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let num_str: String = chars[start..i].iter().collect();
            // Structural grades such as C40 and S355 are not dimensions.
            if start>0 && matches!(chars[start-1], 'C'|'c'|'S'|'s') && (start==1 || !chars[start-2].is_ascii_alphabetic()) {continue;}
            // Peek unit immediately following (skip optional spaces)
            let mut u = i;
            while u < chars.len() && chars[u].is_whitespace() {
                u += 1;
            }
            let tail: String = chars[u..chars.len().min(u + 3)].iter().collect();
            let tail_low = tail.to_lowercase();
            if let Ok(num) = Decimal::from_str_exact(&num_str) {
                if tail_low.starts_with("mm") || tail.starts_with("毫米") {
                    vals.push(num);
                } else if tail_low.starts_with('m') || tail.starts_with('米') {
                    // Convert meters -> mm exactly in Decimal!
                    if let Some(mm)=num.checked_mul(dec!(1000)){vals.push(mm);}
                } else if num >= dec!(100) {
                    // Likely already mm (e.g. 6000x3000x2600)
                    vals.push(num);
                } else if num > Decimal::ZERO && num < dec!(100) {
                    // Likely meters (e.g. "12 x 6 x 4")
                    if let Some(mm)=num.checked_mul(dec!(1000)){vals.push(mm);}
                }
            }
        } else {
            i += 1;
        }
    }
    vals
}

/// Natural Language -> Zero-Float Parametric 3D Entity + Atomic PBS/CBS Tagging + SolidCraft Commands.
pub fn interpret_natural_language(
    prompt: &str,
    project_code: &str,
    next_seq: u32,
    offset_x_mm: i128,
) -> AiModelingPlan {
    let low = prompt.to_lowercase();
    let nums = extract_dimensions_mm(prompt);

    let (category, label, uniclass, role, cbs_code, nrm_sec, boq_desc, unit, recipe, prop_id, color, def_dims) =
        if low.contains("pipe") || (prompt.contains("管") && !prompt.contains("风管")) {
            (
                EntityCategory::MepPipe,
                "AI Process Pipe Segment",
                "Ss_55_70_95",
                "MEP",
                "CBS-05.4.1",
                "NRM2-38.2.1",
                "AI-generated AISI 316L insulated process pipe",
                "m",
                Some("mep_pipe_insulated"),
                "mat-pipe-ss316l",
                "#38bdf8",
                (dec!(8000), dec!(250), dec!(250)),
            )
        } else if low.contains("duct") || low.contains("hvac") || prompt.contains("风管") {
            (
                EntityCategory::MepDuct,
                "AI HVAC Main Duct",
                "Ss_65_40_33",
                "MEP",
                "CBS-05.6.1",
                "NRM2-38.4.1",
                "AI-generated galvanized rectangular HVAC duct",
                "m2",
                None,
                "mat-duct-galv",
                "#a78bfa",
                (dec!(6000), dec!(800), dec!(500)),
            )
        } else if low.contains("switchgear") || low.contains("emc") || prompt.contains("配电") || prompt.contains("电磁") {
            (
                EntityCategory::MepEquipment,
                "AI EMC Shielded Switchgear Module",
                "Ss_70_10_45",
                "ELE",
                "CBS-05.8.1",
                "NRM2-38.6.1",
                "AI-generated EMC shielded copper busway switchgear",
                "nr",
                None,
                "mat-copper-emc",
                "#f59e0b",
                (dec!(3200), dec!(1600), dec!(2400)),
            )
        } else if low.contains("wall") || prompt.contains("墙") {
            (
                EntityCategory::BimWall,
                "AI Insulated External Wall",
                "Ss_25_10_30",
                "ARC",
                "CBS-02.5.1",
                "NRM2-14.1.1",
                "AI-generated PIR insulated external wall panel",
                "m2",
                None,
                "mat-wall-pir",
                "#64748b",
                (dec!(10000), dec!(200), dec!(4000)),
            )
        } else if low.contains("column") || prompt.contains("柱") {
            (
                EntityCategory::BimColumn,
                "AI RC Structural Column",
                "Ss_20_10_75_15",
                "STR",
                "CBS-02.1.1",
                "NRM2-11.1.1",
                "AI-generated C35/45 reinforced concrete column",
                "m3",
                Some("rc_column_composite"),
                "mat-concrete-c35",
                "#94a3b8",
                (dec!(600), dec!(600), dec!(4500)),
            )
        } else if low.contains("slab") || prompt.contains("楼板") || prompt.contains("基础") {
            (
                EntityCategory::BimSlab,
                "AI RC Floor Slab",
                "Ss_30_10_30_25",
                "STR",
                "CBS-02.2.1",
                "NRM2-11.2.1",
                "AI-generated C35/45 suspended floor slab",
                "m3",
                Some("rc_slab_composite"),
                "mat-concrete-c35",
                "#cbd5e1",
                (dec!(10000), dec!(6000), dec!(250)),
            )
        } else {
            (
                EntityCategory::MepSkidFrame,
                "AI Modular Steel Equipment Skid",
                "Ss_20_10_75_85",
                "STR",
                "CBS-02.1.2",
                "NRM2-15.1.1",
                "AI-generated S355 fabricated modular steel equipment skid",
                "kg",
                None,
                "mat-steel-s355",
                "#22d3ee",
                (dec!(6000), dec!(2300), dec!(2500)),
            )
        };

    let l_mm = nums.first().copied().unwrap_or(def_dims.0).max(dec!(100));
    let w_mm = nums.get(1).copied().unwrap_or(def_dims.1).max(dec!(100));
    let h_mm = nums.get(2).copied().unwrap_or(def_dims.2).max(dec!(100));

    let dims = ExactDimension3D {
        length: FixedLength::from_decimal_mm(l_mm).unwrap_or(FixedLength::from_mm(6000)),
        width: FixedLength::from_decimal_mm(w_mm).unwrap_or(FixedLength::from_mm(2300)),
        height: FixedLength::from_decimal_mm(h_mm).unwrap_or(FixedLength::from_mm(2500)),
    };

    let cylinder = if category == EntityCategory::MepPipe {
        Some(ExactCylinder {
            outer_diameter: dims.width,
            wall_thickness: FixedLength::from_mm(10),
            length: dims.length,
        })
    } else {
        None
    };

    let origin = FixedPoint3D::from_mm(offset_x_mm, 1200, 300);
    let pbs = PbsTag::new(
        project_code,
        RibaStage::S4TechnicalDesign,
        "L01",
        uniclass,
        role,
        next_seq,
        label,
    )
    .unwrap();
    let cbs = CbsTag::new("rics-nrm-intl", cbs_code, nrm_sec, boq_desc, unit, recipe).unwrap();

    let ent = EngineeringEntity {
        id: Uuid::new_v4(),
        name: format!("{} #{:02}", label, next_seq),
        assembly_group: if category.domain_group() == "MEP Modular" {
            "AI-Modular-Skid".into()
        } else {
            "AI-Building-Zone".into()
        },
        storey: "L01".into(),
        category,
        origin,
        dims,
        cylinder,
        openings: vec![],
        param_bindings: ParametricBindings::default(),
        classification: TagClassification::Classified { pbs, cbs },
        property_id: Some(prop_id.into()),
        property_overrides: BTreeMap::new(),
        time: TimeConstraint {
            start_day: 35,
            end_day: 75,
            predecessors: vec![],
            lag_days: 0,
            is_temporary: false,
            phase_label: "AI Scheduled Installation".into(),
        },
        locked_by: None,
        color_hex: color.into(),
    };

    let mut script = SolidCraftScript::new();
    script.emit_box_entity(&ent.name, ent.origin, ent.dims);

    let explanation = format!(
        "Parsed zero-float dimensions {} × {} × {} mm -> created {} ({}) with atomic RIBA PBS [{}] + NRM2 CBS [{}] + material [{}].",
        l_mm,
        w_mm,
        h_mm,
        ent.name,
        category.as_str(),
        ent.classification.pbs().unwrap().full_code(),
        cbs_code,
        prop_id
    );

    AiModelingPlan {
        prompt: prompt.to_string(),
        detected_intent: format!("Create {}", category.as_str()),
        confidence_pct: if nums.len() >= 2 { 94 } else { 85 },
        generated_entities: vec![ent],
        solidcraft_commands: script,
        explanation,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfReconstructedItem {
    pub layer: String,
    pub confidence_pct: u8,
    pub entity: EngineeringEntity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxfReconstructionReport {
    pub parsed_segment_count: usize,
    pub parsed_text_count: usize,
    pub reconstructed: Vec<DxfReconstructedItem>,
    pub solidcraft_commands: SolidCraftScript,
}

/// Phase 3: 2D DXF Vector Drawing -> Editable Zero-Float Parametric 3D Reconstruction.
/// Clusters segments by DXF layer into closed bounding footprints, reads `H=xxxx` height text
/// annotations if present, and emits atomic PBS+CBS classified 3D entities.
pub fn reconstruct_3d_from_dxf(
    dxf_content: &str,
    project_code: &str,
    default_height_mm: Decimal,
    start_seq: u32,
) -> DxfReconstructionReport {
    let parsed = parse_dxf_2d(dxf_content);
    // Group segments by layer
    let mut by_layer: BTreeMap<String, Vec<(Decimal, Decimal, Decimal, Decimal)>> = BTreeMap::new();
    for s in &parsed.segments {
        by_layer
            .entry(s.layer.clone())
            .or_default()
            .push((s.x1_mm, s.y1_mm, s.x2_mm, s.y2_mm));
    }

    // Parse height hints per layer from TEXT callouts like "H=3500mm"
    let mut height_hints: BTreeMap<String, Decimal> = BTreeMap::new();
    for t in &parsed.texts {
        if let Some(pos) = t.text.to_uppercase().find("H=") {
            let sub = &t.text[pos + 2..];
            let digits: String = sub
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(h) = Decimal::from_str_exact(&digits) {
                if h > Decimal::ZERO {
                    height_hints.insert(t.layer.clone(), h);
                }
            }
        }
    }

    let mut reconstructed = Vec::new();
    let mut script = SolidCraftScript::new();
    let mut seq = start_seq;

    for (layer, segs) in by_layer {
        if segs.is_empty() {
            continue;
        }
        let mut min_x = segs[0].0;
        let mut max_x = segs[0].0;
        let mut min_y = segs[0].1;
        let mut max_y = segs[0].1;
        for (x1, y1, x2, y2) in &segs {
            min_x = min_x.min(*x1).min(*x2);
            max_x = max_x.max(*x1).max(*x2);
            min_y = min_y.min(*y1).min(*y2);
            max_y = max_y.max(*y1).max(*y2);
        }
        let lx = (max_x - min_x).max(dec!(200));
        let ly = (max_y - min_y).max(dec!(200));
        let lz = height_hints
            .get(&layer)
            .copied()
            .unwrap_or(default_height_mm)
            .max(dec!(200));

        let low = layer.to_lowercase();
        let (cat, uniclass, role, cbs_c, nrm_s, unit, prop_id, color) = if low.contains("wall") {
            (EntityCategory::BimWall, "Ss_25_10_30", "ARC", "CBS-02.5.1", "NRM2-14.1.1", "m2", "mat-wall-pir", "#64748b")
        } else if low.contains("col") {
            (EntityCategory::BimColumn, "Ss_20_10_75_15", "STR", "CBS-02.1.1", "NRM2-11.1.1", "m3", "mat-concrete-c35", "#94a3b8")
        } else if low.contains("skid") || low.contains("steel") {
            (EntityCategory::MepSkidFrame, "Ss_20_10_75_85", "STR", "CBS-02.1.2", "NRM2-15.1.1", "kg", "mat-steel-s355", "#22d3ee")
        } else if low.contains("equip") || low.contains("emc") {
            (EntityCategory::MepEquipment, "Ss_70_10_45", "ELE", "CBS-05.8.1", "NRM2-38.6.1", "nr", "mat-copper-emc", "#f59e0b")
        } else {
            (EntityCategory::BimSlab, "Ss_30_10_30_25", "STR", "CBS-02.2.1", "NRM2-11.2.1", "m3", "mat-concrete-c35", "#cbd5e1")
        };

        let pbs = PbsTag::new(
            project_code,
            RibaStage::S3SpatialCoordination,
            "L01",
            uniclass,
            role,
            seq,
            &format!("2D-Reconstructed {}", layer),
        )
        .unwrap();
        let cbs = CbsTag::new(
            "rics-nrm-intl",
            cbs_c,
            nrm_s,
            &format!("Reconstructed from 2D DXF layer {}", layer),
            unit,
            None,
        )
        .unwrap();

        let ent = EngineeringEntity {
            id: Uuid::new_v4(),
            name: format!("DXF_{}_{:02}", layer, seq),
            assembly_group: "2D-DXF-Reconstructed".into(),
            storey: "L01".into(),
            category: cat,
            origin: FixedPoint3D {
                x: FixedLength::from_decimal_mm(min_x).unwrap_or(FixedLength::ZERO),
                y: FixedLength::from_decimal_mm(min_y).unwrap_or(FixedLength::ZERO),
                z: FixedLength::from_mm(300),
            },
            dims: ExactDimension3D {
                length: FixedLength::from_decimal_mm(lx).unwrap_or(FixedLength::from_mm(1000)),
                width: FixedLength::from_decimal_mm(ly).unwrap_or(FixedLength::from_mm(1000)),
                height: FixedLength::from_decimal_mm(lz).unwrap_or(FixedLength::from_mm(3000)),
            },
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Classified { pbs, cbs },
            property_id: Some(prop_id.into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: color.into(),
        };

        script.emit_box_entity(&ent.name, ent.origin, ent.dims);
        reconstructed.push(DxfReconstructedItem {
            layer,
            confidence_pct: if height_hints.contains_key(&ent.name) || segs.len() >= 4 {
                92
            } else {
                82
            },
            entity: ent,
        });
        seq += 1;
    }

    DxfReconstructionReport {
        parsed_segment_count: parsed.segments.len(),
        parsed_text_count: parsed.texts.len(),
        reconstructed,
        solidcraft_commands: script,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_language_cn_and_en_extracts_exact_mm() {
        let plan = interpret_natural_language("建一个12米x6米x4米的钢结构撬块平台", "EPC01", 9, 0);
        let e = &plan.generated_entities[0];
        assert_eq!(e.dims.length.to_decimal_mm(), dec!(12000));
        assert_eq!(e.dims.width.to_decimal_mm(), dec!(6000));
        assert_eq!(e.dims.height.to_decimal_mm(), dec!(4000));
        assert!(e.classification.is_classified());
    }

    #[test]
    fn duct_and_grade(){
        let a=interpret_natural_language("风管 6000x800x500","EPC01",1,0);
        assert_eq!(a.generated_entities[0].category,EntityCategory::MepDuct);
        assert_eq!(extract_dimensions_mm("S355 钢材 6米 x 2米 x 2米"),vec![dec!(6000),dec!(2000),dec!(2000)]);
    }

    #[test]
    fn dxf_2d_reconstructs_parametric_3d() {
        let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nWALL_NORTH\n10\n0\n20\n0\n11\n8000\n21\n0\n0\nLINE\n8\nWALL_NORTH\n10\n8000\n20\n0\n11\n8000\n21\n250\n0\nTEXT\n8\nWALL_NORTH\n10\n0\n20\n0\n1\nNorth Wall H=3600mm\n0\nENDSEC\n0\nEOF\n";
        let rep = reconstruct_3d_from_dxf(dxf, "EPC01", dec!(3000), 1);
        assert_eq!(rep.reconstructed.len(), 1);
        let e = &rep.reconstructed[0].entity;
        assert_eq!(e.dims.length.to_decimal_mm(), dec!(8000));
        assert_eq!(e.dims.width.to_decimal_mm(), dec!(250));
        assert_eq!(e.dims.height.to_decimal_mm(), dec!(3600));
    }
}
