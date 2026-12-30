#![deny(clippy::float_arithmetic)]

//! Exact Zero-Float Quantity Takeoff (QTO) Engine with NRM2 Measurement & Deduction Rules.
//!
//! Governance:
//! - Strictly excludes `TagClassification::Draft` entities from official QTO & lists them
//!   explicitly in `unclassified_draft_ids` so engineers can audit zero-omission compliance.
//! - Computes every area, volume, mass, and deduction purely in `Decimal` with full formula trace.

use eng_bim::{EngineeringEntity, EntityCategory};
use eng_core::ExactMeasures;
use eng_props::PropertyLibrary;
use eng_tags::TagClassification;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// NRM2 opening deduction threshold: openings < 0.50 m2 are NOT deducted.
pub const NRM2_OPENING_DEDUCTION_THRESHOLD_M2: Decimal = dec!(0.50);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QtoLineItem {
    pub line_id: String,
    pub entity_id: Uuid,
    pub entity_name: String,
    pub pbs_code: String,
    pub cbs_code: String,
    pub nrm_section: String,
    pub description: String,
    pub property_id: String,
    pub unit: String,
    pub raw_quantity: Decimal,
    pub wastage_pct: Decimal,
    pub billable_quantity: Decimal,
    pub mass_kg: Decimal,
    pub formula_audit: String,
    pub is_composite_subitem: bool,
    pub subitem_rate_override: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QtoReport {
    #[serde(default)]
    pub schedule_days: i32,
    pub total_classified_entities: usize,
    pub unclassified_draft_ids: Vec<Uuid>,
    pub unclassified_draft_names: Vec<String>,
    pub lines: Vec<QtoLineItem>,
    pub total_concrete_m3: Decimal,
    pub total_steel_kg: Decimal,
    pub total_mass_kg: Decimal,
    /// Missing/invalid material data prevents complete material quantity or valuation.
    #[serde(default)]
    pub material_issues: Vec<String>,
}

/// Computes exact zero-float analytical geometry measures for an entity.
pub fn measure_entity_exact(entity: &EngineeringEntity) -> ExactMeasures {
    let l = entity.dims.length.to_decimal_m();
    let w = entity.dims.width.to_decimal_m();
    let h = entity.dims.height.to_decimal_m();

    if let Some(ref cyl) = entity.cylinder {
        let vol = cyl.volume_m3();
        let outer = cyl.outer_surface_area_m2();
        return ExactMeasures {
            length_m: cyl.length.to_decimal_m(),
            width_m: cyl.outer_diameter.to_decimal_m(),
            height_m: cyl.outer_diameter.to_decimal_m(),
            gross_area_m2: outer,
            net_area_m2: outer,
            surface_area_m2: outer,
            formwork_area_m2: Decimal::ZERO,
            gross_volume_m3: vol,
            net_volume_m3: vol,
            opening_deduction_m2: Decimal::ZERO,
            opening_count: 0,
            count: Decimal::ONE,
        };
    }

    // Profile bodies carry integrated layer measurements in SI units.
    let profile = |k: &str| {
        entity
            .property_overrides
            .get(k)
            .and_then(|v| v.parse::<Decimal>().ok())
            .filter(|v| *v >= Decimal::ZERO)
    };
    let gross_vol = profile("cad.volume_m3").unwrap_or_else(|| entity.dims.volume_m3());
    let gross_area = match entity.category {
        EntityCategory::BimWall | EntityCategory::BimCurtainWall => entity.dims.elevation_area_m2(),
        EntityCategory::BimSlab | EntityCategory::SiteEarthworks => entity.dims.footprint_area_m2(),
        EntityCategory::MepDuct => entity.dims.lateral_area_m2(),
        _ => entity.dims.footprint_area_m2(),
    };

    let gross_area = match entity.category {
        EntityCategory::SketchExtrusion | EntityCategory::BimSlab => {
            profile("cad.area_m2").unwrap_or(gross_area)
        }
        _ => gross_area,
    };
    // Apply NRM2 deduction rule: only deduct openings >= 0.50 m2
    let mut deducted_area = Decimal::ZERO;
    let mut deducted_vol = Decimal::ZERO;
    for op in &entity.openings {
        let a = op.area_m2();
        if a >= NRM2_OPENING_DEDUCTION_THRESHOLD_M2 {
            deducted_area += a;
            deducted_vol +=
                (a * w).round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero);
        }
    }

    let net_area = (gross_area - deducted_area).max(Decimal::ZERO);
    let net_vol = (gross_vol - deducted_vol).max(Decimal::ZERO);
    let formwork = match entity.category {
        EntityCategory::BimColumn => entity.dims.lateral_area_m2(),
        EntityCategory::BimBeam => {
            // Soffit + 2 sides: (W + 2*H)*L
            ((w + Decimal::from(2) * h) * l)
                .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)
        }
        EntityCategory::BimSlab => entity.dims.footprint_area_m2(),
        EntityCategory::BimWall => (net_area * Decimal::from(2))
            .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero),
        _ => Decimal::ZERO,
    };

    ExactMeasures {
        length_m: l,
        width_m: w,
        height_m: h,
        gross_area_m2: gross_area,
        net_area_m2: net_area,
        surface_area_m2: profile("cad.surface_m2").unwrap_or_else(|| entity.dims.surface_area_m2()),
        formwork_area_m2: formwork,
        gross_volume_m3: gross_vol,
        net_volume_m3: net_vol,
        opening_deduction_m2: deducted_area,
        opening_count: entity.openings.len() as u32,
        count: Decimal::ONE,
    }
}

/// Runs full QTO across all entities using NRM2 rules & composite recipes.
pub fn run_qto(entities: &[EngineeringEntity], prop_lib: &PropertyLibrary) -> QtoReport {
    let mut lines = Vec::new();
    let mut unclassified_draft_ids = Vec::new();
    let mut unclassified_draft_names = Vec::new();
    let mut classified_count = 0usize;
    let mut material_issues=Vec::new();
    let mut total_concrete_m3 = Decimal::ZERO;
    let mut total_steel_kg = Decimal::ZERO;
    let mut total_mass_kg = Decimal::ZERO;

    for ent in entities {
        let line_start = lines.len();
        let (pbs, cbs) = match &ent.classification {
            TagClassification::Draft => {
                unclassified_draft_ids.push(ent.id);
                unclassified_draft_names.push(ent.name.clone());
                continue;
            }
            TagClassification::Classified { pbs, cbs } => {
                classified_count += 1;
                (pbs, cbs)
            }
        };

        let m = measure_entity_exact(ent);
        let prop_id = ent.property_id.clone().unwrap_or_default();
        let profile = prop_lib.get(&prop_id).filter(|p|p.validate().is_ok());
        if profile.is_none(){
            material_issues.push(format!("{} [{}]: missing or invalid material; mass unknown, pricing incomplete",ent.name,ent.id));
        }
        let density=profile.map(|p|p.physical.density_kg_m3).unwrap_or(Decimal::ZERO);
        let wastage=profile.filter(|p|p.cost.unit==cbs.unit).map(|p|p.cost.wastage_pct).unwrap_or(Decimal::ZERO);
        if let Some(p)=profile{if p.cost.unit!=cbs.unit{material_issues.push(format!("{}: CBS unit {} vs material unit {}; billable waste basis unknown",ent.name,cbs.unit,p.cost.unit));}}

        // Physical mass uses actual opening volume, not the NRM2 small-opening
        // commercial deduction threshold. Native cylinder/profile data already
        // account for internal holes; explicit wall openings are separate.
        let physical_vol=if ent.cylinder.is_some(){m.gross_volume_m3}else{
            (m.gross_volume_m3-ent.openings.iter().map(|o|o.area_m2()*m.width_m).sum::<Decimal>()).max(Decimal::ZERO)
        };
        let effective_vol = if ent.category==EntityCategory::MepSkidFrame{(physical_vol*dec!(0.18)).round_dp_with_strategy(6,RoundingStrategy::MidpointAwayFromZero)}else{physical_vol};
        let mass_kg = (effective_vol * density).round_dp_with_strategy(3,RoundingStrategy::MidpointAwayFromZero);
        total_mass_kg += mass_kg;
        if cbs.unit=="kg" && profile.is_none(){continue;}
        if !matches!(cbs.unit.as_str(),"kg"|"m3"|"m2"|"m"|"nr"){
            material_issues.push(format!("{}: unsupported CBS unit {}",ent.name,cbs.unit));continue;
        }
        let (raw_qty, formula) = match cbs.unit.as_str() {
            "m3" => {
                if ent.category == EntityCategory::BimColumn
                    || ent.category == EntityCategory::BimSlab
                    || ent.category == EntityCategory::BimBeam
                {
                    total_concrete_m3 += m.net_volume_m3;
                }
                (
                    m.net_volume_m3,
                    format!(
                        "NetVol = {}m x {}m x {}m - ded({}m2) = {} m3",
                        m.length_m, m.width_m, m.height_m, m.opening_deduction_m2, m.net_volume_m3
                    ),
                )
            }
            "m2" => (
                m.net_area_m2,
                format!(
                    "NetArea = Gross({} m2) - Openings>=0.50m2({} m2) = {} m2",
                    m.gross_area_m2, m.opening_deduction_m2, m.net_area_m2
                ),
            ),
            "m" => (
                m.length_m,
                format!("CenterlineLen = {} m (OD={} m)", m.length_m, m.width_m),
            ),
            "kg" => {
                total_steel_kg += mass_kg;
                (
                    mass_kg,
                    format!(
                        "Mass = EffVol({} m3) x Density({} kg/m3) = {} kg",
                        effective_vol, density, mass_kg
                    ),
                )
            }
            _ => (Decimal::ONE, "Unit Count = 1 nr".to_string()),
        };

        let billable = (raw_qty * (Decimal::ONE + wastage / dec!(100)))
            .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);

        lines.push(QtoLineItem {
            line_id: format!("QTO-{}-MAIN", &ent.id.to_string()[..8]),
            entity_id: ent.id,
            entity_name: ent.name.clone(),
            pbs_code: pbs.full_code(),
            cbs_code: cbs.cbs_code.clone(),
            nrm_section: cbs.nrm_work_section.clone(),
            description: cbs.boq_description.clone(),
            property_id: prop_id.clone(),
            unit: cbs.unit.clone(),
            raw_quantity: raw_qty.round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero),
            wastage_pct: wastage,
            billable_quantity: billable,
            mass_kg,
            formula_audit:format!("{formula} | mass basis physical volume={} m3 x density={} kg/m3; {} | material source: {}",effective_vol,density,if profile.is_none(){"UNKNOWN mass; 0 placeholder"}else if ent.category==EntityCategory::MepSkidFrame{"ESTIMATED skid fill 0.18"}else{"all explicit openings deducted"},profile.map(|p|p.source_description()).unwrap_or("unassigned")),
            is_composite_subitem: false,
            subitem_rate_override: None,
        });

        // Expand Composite CBS Recipes (1 atomic CBS tag -> N deterministic NRM2 sub-lines!)
        if let Some(ref recipe) = cbs.composite_recipe {
            match recipe.as_str() {
                "rc_column_composite" | "rc_slab_composite" => {
                    // Sub-item 1: Formwork (m2)
                    if m.formwork_area_m2 > Decimal::ZERO {
                        let fw_bill = (m.formwork_area_m2 * dec!(1.05))
                            .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);
                        lines.push(QtoLineItem {
                            line_id: format!("QTO-{}-FW", &ent.id.to_string()[..8]),
                            entity_id: ent.id,
                            entity_name: format!("{} [Formwork]", ent.name),
                            pbs_code: pbs.full_code(),
                            cbs_code: format!("{}.FW", cbs.cbs_code),
                            nrm_section: "NRM2-11.13.1".into(),
                            description: format!("Sawn/plywood formwork to {}", ent.name),
                            property_id: prop_id.clone(),
                            unit: "m2".into(),
                            raw_quantity: m
                                .formwork_area_m2
                                .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero),
                            wastage_pct: dec!(5.0),
                            billable_quantity: fw_bill,
                            mass_kg: Decimal::ZERO,
                            formula_audit: format!(
                                "FormworkContactArea = {} m2 (+5% waste)",
                                m.formwork_area_m2
                            ),
                            is_composite_subitem: true,
                            subitem_rate_override: Some(dec!(48.50)),
                        });
                    }
                    // Sub-item 2: B500B Reinforcement Steel (135 kg/m3)
                    let rebar_ratio = dec!(135);
                    let rebar_kg = (m.net_volume_m3 * rebar_ratio)
                        .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);
                    let rebar_bill = (rebar_kg * dec!(1.04))
                        .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);
                    total_steel_kg += rebar_kg;
                    lines.push(QtoLineItem {
                        line_id: format!("QTO-{}-RB", &ent.id.to_string()[..8]),
                        entity_id: ent.id,
                        entity_name: format!("{} [Rebar B500B]", ent.name),
                        pbs_code: pbs.full_code(),
                        cbs_code: format!("{}.RB", cbs.cbs_code),
                        nrm_section: "NRM2-11.20.1".into(),
                        description: format!(
                            "High-tensile B500B bar reinforcement to {}",
                            ent.name
                        ),
                        property_id: prop_id.clone(),
                        unit: "kg".into(),
                        raw_quantity: rebar_kg,
                        wastage_pct: dec!(4.0),
                        billable_quantity: rebar_bill,
                        mass_kg: rebar_kg,
                        formula_audit: format!(
                            "Rebar = NetVol({} m3) x 135 kg/m3 = {} kg (+4% lap/waste)",
                            m.net_volume_m3, rebar_kg
                        ),
                        is_composite_subitem: true,
                        subitem_rate_override: Some(dec!(1.95)),
                    });
                }
                "mep_pipe_insulated" => {
                    // Sub-item: Thermal Insulation & Cladding Jacket (m2 outer area)
                    let ins_bill = (m.surface_area_m2 * dec!(1.05))
                        .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);
                    lines.push(QtoLineItem {
                        line_id: format!("QTO-{}-INS", &ent.id.to_string()[..8]),
                        entity_id: ent.id,
                        entity_name: format!("{} [Thermal Insulation]", ent.name),
                        pbs_code: pbs.full_code(),
                        cbs_code: format!("{}.INS", cbs.cbs_code),
                        nrm_section: "NRM2-38.9.1".into(),
                        description: format!(
                            "50mm elastomeric thermal insulation + Al cladding to {}",
                            ent.name
                        ),
                        property_id: prop_id.clone(),
                        unit: "m2".into(),
                        raw_quantity: m
                            .surface_area_m2
                            .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero),
                        wastage_pct: dec!(5.0),
                        billable_quantity: ins_bill,
                        mass_kg: Decimal::ZERO,
                        formula_audit: format!(
                            "OuterPipeArea = PI x OD x L = {} m2 (+5% waste)",
                            m.surface_area_m2
                        ),
                        is_composite_subitem: true,
                        subitem_rate_override: Some(dec!(62.00)),
                    });
                }
                _ => {}
            }
        }
        if ent.property_overrides.get("cad.source_sketch_stale").is_some_and(|v| v == "true") || ent.property_overrides.get("cad.feature_dependency_stale").is_some_and(|v| v == "true") {
            for line in &mut lines[line_start..] {
                line.formula_audit.push_str(" | REVIEW: source sketch changed or model feature dependency requires review; quantity is committed model, not rebuilt geometry");
            }
        }
    }

    QtoReport {
        schedule_days: eng_bim::schedule_days(entities),
        total_classified_entities: classified_count,
        material_issues,
        unclassified_draft_ids,
        unclassified_draft_names,
        lines,
        total_concrete_m3: total_concrete_m3
            .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero),
        total_steel_kg: total_steel_kg
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        total_mass_kg: total_mass_kg
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eng_bim::{ParametricBindings, TimeConstraint};
    use eng_core::{ExactDimension3D, ExactOpening, FixedLength, FixedPoint3D};
    use eng_tags::{CbsTag, PbsTag, RibaStage};
    use std::collections::BTreeMap;

    #[test]
    fn nrm2_deducts_only_openings_at_or_above_0_50_m2() {
        let wall = EngineeringEntity {
            id: Uuid::new_v4(),
            name: "North Wall".into(),
            assembly_group: "Building".into(),
            storey: "L01".into(),
            category: EntityCategory::BimWall,
            origin: FixedPoint3D::ORIGIN,
            dims: ExactDimension3D::from_mm(10_000, 200, 4_000), // 40 m2 gross
            cylinder: None,
            openings: vec![
                ExactOpening {
                    id: "op1".into(),
                    label: "Small Louver (0.36 m2 - NOT deducted)".into(),
                    width: FixedLength::from_mm(600),
                    height: FixedLength::from_mm(600),
                    offset_x: FixedLength::from_mm(1000),
                    sill_height: FixedLength::from_mm(2000),
                },
                ExactOpening {
                    id: "op2".into(),
                    label: "Double Door (4.00 m2 - DEDUCTED)".into(),
                    width: FixedLength::from_mm(2000),
                    height: FixedLength::from_mm(2000),
                    offset_x: FixedLength::from_mm(4000),
                    sill_height: FixedLength::ZERO,
                },
            ],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Classified {
                pbs: PbsTag::new(
                    "EPC",
                    RibaStage::S4TechnicalDesign,
                    "L01",
                    "Ss_25_10_30",
                    "ARC",
                    1,
                    "Wall",
                )
                .unwrap(),
                cbs: CbsTag::new(
                    "rics-nrm-intl",
                    "CBS-02.5.1",
                    "NRM2-14.1.1",
                    "Wall",
                    "m2",
                    None,
                )
                .unwrap(),
            },
            property_id: Some("mat-wall-pir".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: "#94a3b8".into(),
        };
        let m = measure_entity_exact(&wall);
        assert_eq!(m.gross_area_m2, dec!(40));
        assert_eq!(m.opening_deduction_m2, dec!(4)); // 0.36 m2 ignored!
        assert_eq!(m.net_area_m2, dec!(36));
        let baseline = run_qto(&[wall.clone()], &PropertyLibrary::default());
        // 8m³ gross less both 0.36m² and 4m² physical openings × 0.2m = 7.128m³.
        assert_eq!(baseline.total_mass_kg,dec!(1283.04));
        assert_eq!(baseline.lines[0].raw_quantity,dec!(36)); // commercial area unchanged
        let mut stale = wall;
        stale.property_overrides.insert("cad.source_sketch_stale".into(), "true".into());
        let reviewed = run_qto(&[stale.clone()], &PropertyLibrary::default());
        stale.property_overrides.remove("cad.source_sketch_stale");stale.property_overrides.insert("cad.feature_dependency_stale".into(),"true".into());
        let dependent=run_qto(&[stale],&PropertyLibrary::default());
        assert_eq!(reviewed.lines.len(),dependent.lines.len());
        for (old,new) in reviewed.lines.iter().zip(&dependent.lines){assert_eq!(old.raw_quantity,new.raw_quantity);assert_eq!(old.formula_audit,new.formula_audit);}
        assert!(!baseline.lines.is_empty());
        assert_eq!(baseline.lines.len(), reviewed.lines.len());
        for (old, new) in baseline.lines.iter().zip(&reviewed.lines) {
            assert_eq!(old.raw_quantity, new.raw_quantity);
            assert_eq!(old.billable_quantity, new.billable_quantity);
            assert!(new.formula_audit.contains("REVIEW: source sketch changed"));
        }
    }
}
