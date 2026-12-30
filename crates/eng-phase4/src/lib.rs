#![deny(clippy::float_arithmetic)]

//! Phase 4 Enterprise Scale & High-Value Strategic Engines (Zero-Float):
//! 1. Large-Scene Exact `i128` Spatial Cell Index + WebGPU Instancing Batcher (10,000+ elements)
//! 2. Model & Cost Version Diff / Variation Order (VO / Change Order) Automated Reconciliation
//! 3. Multi-Objective Value Engineering Pareto Optimizer (Cost vs. 6D Carbon vs. Safety Factor)

use eng_bim::EngineeringEntity;
use eng_core::{ExactBBox3D, FixedLength, FxRates};
use eng_costing::{evaluate_costing, CostingConfig};
use eng_props::PropertyLibrary;
use eng_qto::run_qto;
use eng_sim::{run_simulation, SimulationDomain, SimulationRequest};
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;
mod vo_reconcile;
pub use vo_reconcile::{VoReconciliation,VoLineReconciliation,VoLineSide,VoFeeReconciliation};

// ============================================================================
// 1. Large-Scene Exact i128 Spatial Index & GPU Instancing Batcher
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstancingBatch {
    pub batch_key: String,
    pub category: String,
    pub dims_mm: String,
    pub property_id: String,
    pub instance_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LargeSceneSpatialStats {
    pub total_entities: usize,
    pub spatial_cell_size_mm: Decimal,
    pub occupied_cells: usize,
    pub unique_instancing_batches: usize,
    pub draw_call_reduction_pct: Decimal,
    pub top_batches: Vec<InstancingBatch>,
}

/// Exact `i128` uniform spatial grid + WebGPU instancing batcher (supports 10,000+ elements).
pub struct ExactSpatialIndex {
    pub cell_size_nm: i128,
    cells: HashMap<(i128, i128, i128), Vec<usize>>,
}

impl ExactSpatialIndex {
    pub fn build(entities: &[EngineeringEntity], cell_size: FixedLength) -> Self {
        let cell_nm = cell_size.as_nm().max(1_000_000_000); // min 1m cell
        let mut cells: HashMap<(i128, i128, i128), Vec<usize>> = HashMap::new();
        for (idx, e) in entities.iter().enumerate() {
            let b = e.bbox();
            let ix0 = b.min.x.as_nm().div_euclid(cell_nm);
            let ix1 = b.max.x.as_nm().div_euclid(cell_nm);
            let iy0 = b.min.y.as_nm().div_euclid(cell_nm);
            let iy1 = b.max.y.as_nm().div_euclid(cell_nm);
            let iz0 = b.min.z.as_nm().div_euclid(cell_nm);
            let iz1 = b.max.z.as_nm().div_euclid(cell_nm);
            for ix in ix0..=ix1 {
                for iy in iy0..=iy1 {
                    for iz in iz0..=iz1 {
                        cells.entry((ix, iy, iz)).or_default().push(idx);
                    }
                }
            }
        }
        Self {
            cell_size_nm: cell_nm,
            cells,
        }
    }

    pub fn query_bbox(&self, region: &ExactBBox3D) -> Vec<usize> {
        let ix0 = region.min.x.as_nm().div_euclid(self.cell_size_nm);
        let ix1 = region.max.x.as_nm().div_euclid(self.cell_size_nm);
        let iy0 = region.min.y.as_nm().div_euclid(self.cell_size_nm);
        let iy1 = region.max.y.as_nm().div_euclid(self.cell_size_nm);
        let iz0 = region.min.z.as_nm().div_euclid(self.cell_size_nm);
        let iz1 = region.max.z.as_nm().div_euclid(self.cell_size_nm);
        let mut found = Vec::new();
        for ix in ix0..=ix1 {
            for iy in iy0..=iy1 {
                for iz in iz0..=iz1 {
                    if let Some(list) = self.cells.get(&(ix, iy, iz)) {
                        found.extend_from_slice(list);
                    }
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    pub fn compute_stats(&self, entities: &[EngineeringEntity]) -> LargeSceneSpatialStats {
        let mut batches: BTreeMap<String, InstancingBatch> = BTreeMap::new();
        for e in entities {
            let prop = e.property_id.as_deref().unwrap_or("none");
            let dims_s = format!(
                "{}x{}x{}",
                e.dims.length.to_decimal_mm(),
                e.dims.width.to_decimal_mm(),
                e.dims.height.to_decimal_mm()
            );
            let key = format!("{}|{}|{}", e.category.as_str(), dims_s, prop);
            let entry = batches.entry(key.clone()).or_insert(InstancingBatch {
                batch_key: key,
                category: e.category.as_str().to_string(),
                dims_mm: dims_s,
                property_id: prop.to_string(),
                instance_count: 0,
            });
            entry.instance_count += 1;
        }
        let unique = batches.len();
        let total = entities.len();
        let reduction = if total > 0 {
            ((Decimal::from((total.saturating_sub(unique)) as u64) * dec!(100))
                / Decimal::from(total as u64))
            .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero)
        } else {
            Decimal::ZERO
        };
        let mut top: Vec<InstancingBatch> = batches.into_values().collect();
        top.sort_by(|a, b| b.instance_count.cmp(&a.instance_count));
        top.truncate(8);

        LargeSceneSpatialStats {
            total_entities: total,
            spatial_cell_size_mm: FixedLength(self.cell_size_nm).to_decimal_mm(),
            occupied_cells: self.cells.len(),
            unique_instancing_batches: unique,
            draw_call_reduction_pct: reduction,
            top_batches: top,
        }
    }
}

// ============================================================================
// 2. Version Diff & Variation Order (VO / Change Order) Automated Reconciliation
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoChangeKind {
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoDiffItem {
    pub entity_id: Uuid,
    pub entity_name: String,
    pub change_kind: VoChangeKind,
    pub geometry_delta_summary: String,
    pub baseline_cost: Option<Decimal>,
    pub revised_cost: Option<Decimal>,
    pub cost_delta: Option<Decimal>,
    pub carbon_delta_kgco2e: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariationOrderReport {
    #[serde(default)] pub reconciliation:VoReconciliation,
    pub vo_number: String,
    pub baseline_revision: u32,
    pub revised_revision: u32,
    pub currency_code: String,
    pub baseline_grand_total: Option<Decimal>,
    pub revised_grand_total: Option<Decimal>,
    #[serde(default)] pub baseline_priced_subtotal:Decimal,
    #[serde(default)] pub current_priced_subtotal:Decimal,
    #[serde(default)] pub priced_subtotal_difference:Decimal,
    #[serde(default)] pub known_carbon_subtotal_difference_tco2e:Decimal,
    #[serde(default)]
    pub baseline_days: i32,
    #[serde(default)]
    pub revised_days: i32,
    pub net_vo_cost_delta: Option<Decimal>,
    pub net_vo_carbon_delta_tco2e: Option<Decimal>,
    pub added_count: usize,
    pub removed_count: usize,
    pub modified_count: usize,
    pub items: Vec<VoDiffItem>,
    #[serde(default)] pub pricing_issues:Vec<String>,
    #[serde(default)] pub carbon_issues:Vec<String>,
}

/// Computes an audited Variation Order (VO) comparing Baseline vs Revised model states.
pub fn compute_vo_diff(
    vo_number: &str,
    baseline_rev: u32,
    baseline_entities: &[EngineeringEntity],
    revised_rev: u32,
    revised_entities: &[EngineeringEntity],
    prop_lib: &PropertyLibrary,
    cost_cfg: &CostingConfig,
    fx: &FxRates,
) -> VariationOrderReport {
    compare_vo_snapshots(vo_number, baseline_rev, baseline_entities, prop_lib, cost_cfg,
        revised_rev, revised_entities, prop_lib, cost_cfg, fx)
}

/// Preserve historical rates, fees and quantities. Normalize both sides into
/// the current display currency using one FX table before subtracting.
pub fn compare_vo_snapshots(
    vo_number: &str,
    baseline_rev: u32,
    baseline_entities: &[EngineeringEntity],
    baseline_lib: &PropertyLibrary,
    baseline_cfg: &CostingConfig,
    revised_rev: u32,
    revised_entities: &[EngineeringEntity],
    prop_lib: &PropertyLibrary,
    cost_cfg: &CostingConfig,
    fx: &FxRates,
) -> VariationOrderReport {
    let mut previous = baseline_cfg.clone();
    previous.display_currency = cost_cfg.display_currency;
    previous.normalize_fx_to(cost_cfg);
    let q_base = run_qto(baseline_entities, baseline_lib);
    let c_base = evaluate_costing(&q_base, baseline_lib, &previous, fx);
    let q_rev = run_qto(revised_entities, prop_lib);
    let c_rev = evaluate_costing(&q_rev, prop_lib, cost_cfg, fx);

    let mut base_cost_by_id: HashMap<Uuid, (Decimal, Decimal)> = HashMap::new();
    for l in &c_base.boq_lines {
        let e = base_cost_by_id
            .entry(l.entity_id)
            .or_insert((Decimal::ZERO, Decimal::ZERO));
        e.0 += l.line_total;
    }
    for l in &c_base.carbon_lines{base_cost_by_id.entry(l.entity_id).or_insert((Decimal::ZERO,Decimal::ZERO)).1+=l.carbon_kgco2e;}
    let mut rev_cost_by_id: HashMap<Uuid, (Decimal, Decimal)> = HashMap::new();
    for l in &c_rev.boq_lines {
        let e = rev_cost_by_id
            .entry(l.entity_id)
            .or_insert((Decimal::ZERO, Decimal::ZERO));
        e.0 += l.line_total;
    }

    for l in &c_rev.carbon_lines{rev_cost_by_id.entry(l.entity_id).or_insert((Decimal::ZERO,Decimal::ZERO)).1+=l.carbon_kgco2e;}
    let base_map: HashMap<Uuid, &EngineeringEntity> =
        baseline_entities.iter().map(|e| (e.id, e)).collect();
    let rev_map: HashMap<Uuid, &EngineeringEntity> =
        revised_entities.iter().map(|e| (e.id, e)).collect();

    let mut items = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut modified = 0usize;

    for (id, r) in &rev_map {
        let (rc, rcarb) = rev_cost_by_id.get(id).copied().unwrap_or((Decimal::ZERO, Decimal::ZERO));
        match base_map.get(id) {
            None => {
                added += 1;
                items.push(VoDiffItem {
                    entity_id: *id,
                    entity_name: r.name.clone(),
                    change_kind: VoChangeKind::Added,
                    geometry_delta_summary: format!(
                        "NEW {}x{}x{} mm",
                        r.dims.length.to_decimal_mm(),
                        r.dims.width.to_decimal_mm(),
                        r.dims.height.to_decimal_mm()
                    ),
                    baseline_cost: Some(Decimal::ZERO),
                    revised_cost: Some(rc),
                    cost_delta: Some(rc),
                    carbon_delta_kgco2e: Some(rcarb),
                });
            }
            Some(b) => {
                let (bc, bcarb) = base_cost_by_id.get(id).copied().unwrap_or((Decimal::ZERO, Decimal::ZERO));
                if b != r || bc != rc || bcarb != rcarb {
                    modified += 1;
                    items.push(VoDiffItem {
                        entity_id: *id,
                        entity_name: r.name.clone(),
                        change_kind: VoChangeKind::Modified,
                        geometry_delta_summary: {
                            let mut changes = Vec::new();
                            if b.name != r.name { changes.push(format!("{} → {}", b.name, r.name)); }
                            if b.origin != r.origin { changes.push("位置".into()); }
                            if b.dims != r.dims {
                                changes.push(format!("{}×{}×{} → {}×{}×{} mm",
                                    b.dims.length.to_decimal_mm(), b.dims.width.to_decimal_mm(), b.dims.height.to_decimal_mm(),
                                    r.dims.length.to_decimal_mm(), r.dims.width.to_decimal_mm(), r.dims.height.to_decimal_mm()));
                            }
                            if b.property_id != r.property_id { changes.push(format!("材料 {:?} → {:?}", b.property_id, r.property_id)); }
                            if b.classification != r.classification { changes.push("PBS/CBS".into()); }
                            if b.time != r.time { changes.push(format!("时序 D{}–{} → D{}–{}",b.time.start_day,b.time.end_day,r.time.start_day,r.time.end_day)); }
                            if bc != rc { changes.push("直接费".into()); }
                            if bcarb != rcarb { changes.push("碳排".into()); }
                            if changes.is_empty() { changes.push("构件属性".into()); }
                            changes.join(" · ")
                        },
                        baseline_cost: Some(bc),
                        revised_cost: Some(rc),
                        cost_delta: Some(rc - bc),
                        carbon_delta_kgco2e: Some(rcarb - bcarb),
                    });
                }
            }
        }
    }

    for (id, b) in &base_map {
        if !rev_map.contains_key(id) {
            removed += 1;
            let (bc, bcarb) = base_cost_by_id.get(id).copied().unwrap_or((Decimal::ZERO, Decimal::ZERO));
            items.push(VoDiffItem {
                entity_id: *id,
                entity_name: b.name.clone(),
                change_kind: VoChangeKind::Removed,
                geometry_delta_summary: format!(
                    "REMOVED {}x{}x{} mm",
                    b.dims.length.to_decimal_mm(),
                    b.dims.width.to_decimal_mm(),
                    b.dims.height.to_decimal_mm()
                ),
                baseline_cost: Some(bc),
                revised_cost: Some(Decimal::ZERO),
                cost_delta: Some(-bc),
                carbon_delta_kgco2e: Some(-bcarb),
            });
        }
    }

    items.sort_by_key(|item| item.entity_id);
    let reconciliation=vo_reconcile::reconcile(baseline_entities,revised_entities,&q_base,&q_rev,&c_base,&c_rev,baseline_cfg);
    if !reconciliation.pricing_complete{for i in &mut items{i.baseline_cost=None;i.revised_cost=None;i.cost_delta=None;}}
    if !reconciliation.carbon_complete{for i in &mut items{i.carbon_delta_kgco2e=None;}}
    VariationOrderReport {
        reconciliation:reconciliation.clone(),
        vo_number: vo_number.to_string(),
        baseline_revision: baseline_rev,
        revised_revision: revised_rev,
        currency_code: c_rev.currency.code().to_string(),
        baseline_grand_total: reconciliation.pricing_complete.then_some(c_base.grand_total_incl_tax),
        baseline_priced_subtotal:c_base.grand_total_incl_tax,
        current_priced_subtotal:c_rev.grand_total_incl_tax,
        priced_subtotal_difference:c_rev.grand_total_incl_tax-c_base.grand_total_incl_tax,
        known_carbon_subtotal_difference_tco2e:c_rev.total_embodied_carbon_tco2e-c_base.total_embodied_carbon_tco2e,
        revised_grand_total: reconciliation.pricing_complete.then_some(c_rev.grand_total_incl_tax),
        baseline_days: q_base.schedule_days,
        revised_days: q_rev.schedule_days,
        net_vo_cost_delta: reconciliation.pricing_complete.then_some(c_rev.grand_total_incl_tax - c_base.grand_total_incl_tax),
        net_vo_carbon_delta_tco2e: reconciliation.carbon_complete.then_some(c_rev.total_embodied_carbon_tco2e - c_base.total_embodied_carbon_tco2e),
        added_count: added,
        removed_count: removed,
        modified_count: modified,
        items,
        pricing_issues:c_base.pricing_issues.iter().map(|s|format!("Baseline: {s}")).chain(c_rev.pricing_issues.iter().map(|s|format!("Current: {s}"))).chain(reconciliation.issues.iter().cloned()).chain(reconciliation.pricing_reconciliation_issues.iter().cloned()).collect(),
        carbon_issues:c_base.carbon_issues.iter().map(|s|format!("Baseline: {s}")).chain(c_rev.carbon_issues.iter().map(|s|format!("Current: {s}"))).chain(reconciliation.issues.iter().cloned()).collect(),
    }
}

// ============================================================================
// 3. Value Engineering Multi-Objective Pareto Optimizer (Cost vs Carbon vs SF)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParetoCandidate {
    pub option_id: String,
    pub material_id: String,
    pub material_name: String,
    pub section_height_mm: Decimal,
    pub direct_cost: Decimal,
    pub embodied_carbon_kgco2e: Decimal,
    pub safety_factor: Decimal,
    pub feasible: bool,
    pub is_pareto_optimal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParetoOptimizationReport {
    pub target_entity_id: Uuid,
    pub target_entity_name: String,
    pub applied_load_kn_m2: Decimal,
    pub min_required_sf: Decimal,
    pub candidates: Vec<ParetoCandidate>,
    pub recommended_option_id: Option<String>,
}

/// Evaluates section-depth & material combinations to find the Cost-vs-Carbon Pareto Frontier
/// subject to structural Safety Factor >= `min_required_sf`.
pub fn run_pareto_optimization(
    entity: &EngineeringEntity,
    prop_lib: &PropertyLibrary,
    cost_cfg: &CostingConfig,
    fx: &FxRates,
    applied_load_kn_m2: Decimal,
    min_required_sf: Decimal,
) -> ParetoOptimizationReport {
    let base_h_mm = entity.dims.height.to_decimal_mm();
    let height_factors = [dec!(0.75), dec!(0.90), dec!(1.00), dec!(1.15), dec!(1.30)];
    let candidate_mats = ["mat-steel-s355", "mat-concrete-c35", "mat-wall-pir"];

    let mut candidates = Vec::new();
    let mut idx = 1usize;

    for mat_id in candidate_mats {
        let Some(prof) = prop_lib.get(mat_id) else {
            continue;
        };
        for factor in height_factors {
            let h_mm = (base_h_mm * factor)
                .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
                .max(dec!(150));
            let mut variant = entity.clone();
            variant.dims.height = FixedLength::from_decimal_mm(h_mm).unwrap_or(entity.dims.height);
            variant.property_id = Some(mat_id.to_string());

            let Ok(sim) = run_simulation(
                &variant,
                prop_lib,
                &SimulationRequest {
                    entity_id: variant.id,
                    domain: SimulationDomain::PhysicalStructural,
                    load_param: applied_load_kn_m2,
                    secondary_param: dec!(250),
                    structural_load_kind:eng_sim::StructuralLoadKind::PressureKnm2,
                    structural_point_kn:Decimal::ZERO,
                    structural_screen_factor:min_required_sf.max(dec!(1.5)),
                    plate:None,
                },
            )else{continue;};

            let qto = run_qto(&[variant], prop_lib);
            let cost = evaluate_costing(&qto, prop_lib, cost_cfg, fx);
            let carbon_kg = (cost.total_embodied_carbon_tco2e * dec!(1000))
                .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero);

            let feasible = sim.safety_factor >= min_required_sf && sim.passed && cost.pricing_issues.is_empty() && qto.unclassified_draft_ids.is_empty();
            candidates.push(ParetoCandidate {
                option_id: format!("OPT-{:02}", idx),
                material_id: mat_id.to_string(),
                material_name: prof.name.clone(),
                section_height_mm: h_mm,
                direct_cost: cost.direct_cost_total,
                embodied_carbon_kgco2e: carbon_kg,
                safety_factor: sim.safety_factor,
                feasible,
                is_pareto_optimal: false,
            });
            idx += 1;
        }
    }

    // Determine non-dominated Pareto Frontier among feasible solutions (minimize Cost & Carbon)
    let len = candidates.len();
    for i in 0..len {
        if !candidates[i].feasible {
            continue;
        }
        let mut dominated = false;
        for j in 0..len {
            if i == j || !candidates[j].feasible {
                continue;
            }
            let better_or_eq_cost = candidates[j].direct_cost <= candidates[i].direct_cost;
            let better_or_eq_carb =
                candidates[j].embodied_carbon_kgco2e <= candidates[i].embodied_carbon_kgco2e;
            let strictly_better = candidates[j].direct_cost < candidates[i].direct_cost
                || candidates[j].embodied_carbon_kgco2e < candidates[i].embodied_carbon_kgco2e;
            if better_or_eq_cost && better_or_eq_carb && strictly_better {
                dominated = true;
                break;
            }
        }
        if !dominated {
            candidates[i].is_pareto_optimal = true;
        }
    }

    // Recommend lowest-cost Pareto-optimal feasible option
    let recommended = candidates
        .iter()
        .filter(|c| c.is_pareto_optimal)
        .min_by_key(|c| c.direct_cost)
        .map(|c| c.option_id.clone());

    ParetoOptimizationReport {
        target_entity_id: entity.id,
        target_entity_name: entity.name.clone(),
        applied_load_kn_m2,
        min_required_sf,
        candidates,
        recommended_option_id: recommended,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eng_bim::{EntityCategory, ParametricBindings, TimeConstraint};
    use eng_core::{ExactDimension3D, FixedPoint3D};
    use eng_tags::TagClassification;

    #[test]
    fn spatial_index_handles_10000_entities_exact_i128() {
        let mut ents = Vec::with_capacity(10_000);
        for i in 0..10_000i128 {
            let x = (i % 100) * 4000;
            let y = (i / 100) * 4000;
            ents.push(EngineeringEntity {
                id: Uuid::new_v4(),
                name: format!("Col-{i}"),
                assembly_group: "MegaGrid".into(),
                storey: "L01".into(),
                category: EntityCategory::BimColumn,
                origin: FixedPoint3D::from_mm(x, y, 0),
                dims: ExactDimension3D::from_mm(500, 500, 4000),
                cylinder: None,
                openings: vec![],
                param_bindings: ParametricBindings::default(),
                classification: TagClassification::Draft,
                property_id: Some("mat-concrete-c35".into()),
                property_overrides: BTreeMap::new(),
                time: TimeConstraint::default(),
                locked_by: None,
                color_hex: "#94a3b8".into(),
            });
        }
        let index = ExactSpatialIndex::build(&ents, FixedLength::from_m(20));
        let stats = index.compute_stats(&ents);
        assert_eq!(stats.total_entities, 10_000);
        assert_eq!(stats.unique_instancing_batches, 1);
        assert!(stats.draw_call_reduction_pct >= dec!(99.9));

        let query = ExactBBox3D {
            min: FixedPoint3D::from_mm(0, 0, 0),
            max: FixedPoint3D::from_mm(8000, 8000, 5000),
        };
        let hits = index.query_bbox(&query);
        assert!(!hits.is_empty());
    }
}
