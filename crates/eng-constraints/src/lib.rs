#![deny(clippy::float_arithmetic)]

//! Parametric Spatial, 4D Temporal, and Custom Engineering Constraint Engine (fixed coordinates / decimal accounting; bounded numeric layer geometry).
//!
//! - i128 broad-phase AABB, exact solid boxes, bounded numerical layer-body narrow phase
//! - 4D Temporal Predecessor & Schedule Validation + Automatic 5D Monthly Cash-Flow S-Curve
//! - Custom Engineering Rule Assertions (Budget Cap, Carbon Cap, Clearance, DfMA Envelope)

use eng_bim::{check_dfma_transport_envelope, DfmaEnvelopeReport, EngineeringEntity};
use eng_costing::CostSummaryReport;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;
mod spatial;
mod cpm;
pub use cpm::{daily_cpm,MAX_PLAN_DAY};
pub use spatial::{pair as spatial_pair,is_plain_solid_box,SpatialBasis,SpatialPair,axis_mate_check,valid_bounds as valid_spatial_source};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashPair {
    pub entity_a_id: Uuid,
    pub entity_a_name: String,
    pub entity_b_id: Uuid,
    pub entity_b_name: String,
    pub overlap_volume_m3: Decimal,
    pub overlap_x_mm: Decimal,
    pub overlap_y_mm: Decimal,
    pub overlap_z_mm: Decimal,
    pub severity: String, // simultaneous actual or unresolved candidate vs temporal
    #[serde(default)]
    pub basis:SpatialBasis,
    #[serde(default)]
    pub detail:String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashFlowPoint {
    pub month_index: i32,
    pub label: String,
    pub period_cost: Decimal,
    pub cumulative_cost: Decimal,
    pub active_entity_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintCheckResult {
    pub id: String,
    pub kind: String, // "SPATIAL" | "TEMPORAL_4D" | "COST_5D" | "CARBON_6D" | "DFMA" | "CUSTOM"
    pub title: String,
    pub passed: bool,
    pub actual_value: String,
    pub threshold: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq,Eq,Serialize,Deserialize)]
pub struct CustomRuleSpec {
    pub id: String,
    pub title: String,
    pub metric: String,
    pub max_limit: Decimal,
    #[serde(default)] pub version:u32,
    #[serde(default)] pub unit:String,
    #[serde(default)] pub evidence:String,
    #[serde(default)] pub enabled:bool,
}
impl CustomRuleSpec{
    pub fn validate(&self)->Result<(),String>{
        if self.id.trim().is_empty()||self.title.trim().is_empty()||self.title.chars().count()>128||self.version==0{return Err("rule ID, title and positive version are required".into());}
        let unit_ok=match self.metric.as_str(){
            "grand_total_incl_tax"=>matches!(self.unit.as_str(),"USD"|"EUR"|"GBP"|"CNY"|"SAR"|"AED"),
            "total_carbon_tco2e"=>self.unit=="tCO2e",
            "max_duration_days"=>self.unit=="day",
            "clash_count"=>self.unit=="pair",
            _=>return Err(format!("unsupported project rule metric {}",self.metric)),
        };
        if !unit_ok{return Err(format!("invalid unit {} for rule metric {}",self.unit,self.metric));}
        if self.max_limit<Decimal::ZERO||self.max_limit>dec!(1000000000000)||self.max_limit.normalize().scale()>6{return Err("rule limit must be 0–10^12 with up to 6 decimals".into());}
        if matches!(self.metric.as_str(),"max_duration_days"|"clash_count")&&self.max_limit.fract()!=Decimal::ZERO{return Err("day/pair limits must be integers".into());}
        if self.enabled&&(self.evidence.trim().is_empty()||self.evidence.chars().count()>500){return Err("enabled project rule requires 1–500 characters of evidence".into());}
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintEvaluationReport {
    pub clashes: Vec<ClashPair>,
    pub dfma_reports: Vec<DfmaEnvelopeReport>,
    pub cash_flow_s_curve: Vec<CashFlowPoint>,
    pub total_schedule_days: i32,
    pub checks: Vec<ConstraintCheckResult>,
    pub all_passed: bool,
}

/// Broad phase and supported narrow phase; unresolved envelope overlaps remain candidates.
pub fn detect_clashes(entities: &[EngineeringEntity]) -> Vec<ClashPair> {
    let mut clashes = Vec::new();
    for i in 0..entities.len() {
        for j in (i + 1)..entities.len() {
            let a = &entities[i];
            let b = &entities[j];
            if let Some(inter) = spatial::aabb_candidate(a,b) {
                let spatial=spatial_pair(a,b);
                if spatial.basis!=SpatialBasis::BoundsOnly&&spatial.overlap_volume_m3<=Decimal::ZERO{continue;}

                // Check if both exist simultaneously in 4D time
                let a_end = if a.time.is_temporary {
                    a.time.end_day
                } else {
                    i32::MAX
                };
                let b_end = if b.time.is_temporary {
                    b.time.end_day
                } else {
                    i32::MAX
                };
                let time_overlap = a.time.start_day <= b_end && b.time.start_day <= a_end;
                clashes.push(ClashPair {
                    entity_a_id: a.id,
                    entity_a_name: a.name.clone(),
                    entity_b_id: b.id,
                    entity_b_name: b.name.clone(),
                    overlap_volume_m3: spatial.overlap_volume_m3,
                    basis:spatial.basis,detail:spatial.detail,
                    overlap_x_mm: inter.size_x().to_decimal_mm(),
                    overlap_y_mm: inter.size_y().to_decimal_mm(),
                    overlap_z_mm: inter.size_z().to_decimal_mm(),
                    severity: if time_overlap {
                        "HARD_CLASH".into()
                    } else {
                        "TEMPORAL_SAFE".into()
                    },
                });
            }
        }
    }
    clashes
}

/// Computes 5D monthly cash-flow S-Curve directly from 4D entity windows + priced BOQ lines.
pub fn compute_5d_cash_flow(
    entities: &[EngineeringEntity],
    cost: &CostSummaryReport,
) -> (i32, Vec<CashFlowPoint>) {
    let max_day = eng_bim::schedule_days(entities);
    let total_months = ((max_day.saturating_sub(1)) / 30 + 1).max(1);

    // Map entity_id -> total direct BOQ cost
    let mut entity_cost: HashMap<Uuid, Decimal> = HashMap::new();
    for line in &cost.boq_lines {
        *entity_cost.entry(line.entity_id).or_insert(Decimal::ZERO) += line.line_total;
    }

    // Spread indirects/fees/tax proportionally over total months
    let fee_and_tax = cost.indirect_and_fees_total + cost.tax_total;
    // Differences of rounded cumulative shares conserve each line's final cent.
    let share = |amount: Decimal, elapsed: i32, duration: i32| {
        (amount * Decimal::from(elapsed) / Decimal::from(duration))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
    };

    let mut curve = Vec::new();
    let mut cumulative = Decimal::ZERO;

    for m in 1..=total_months {
        let m_start = (m - 1) * 30 + 1;
        let m_end = m.saturating_mul(30).min(max_day.max(1));
        let mut period_direct = Decimal::ZERO;
        let mut active_cnt = 0usize;

        for ent in entities {
            if ent.is_reference_geometry(){continue;}
            let s = ent.time.start_day.max(1);
            let e = ent.time.end_day.max(s);
            let overlap_start = s.max(m_start);
            let overlap_end = e.min(m_end);
            if overlap_start <= overlap_end {
                active_cnt += 1;
                if let Some(&ec) = entity_cost.get(&ent.id) {
                    period_direct += share(ec, overlap_end - s + 1, e - s + 1)
                        - share(ec, overlap_start - s, e - s + 1);
                }
            }
        }

        let monthly_indirect =
            share(fee_and_tax, m, total_months) - share(fee_and_tax, m - 1, total_months);
        let period_cost = (period_direct + monthly_indirect)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        cumulative = (cumulative + period_cost)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

        curve.push(CashFlowPoint {
            month_index: m,
            label: format!("M{:02} (D{}-D{})", m, m_start, m_end),
            period_cost,
            cumulative_cost: cumulative,
            active_entity_count: active_cnt,
        });
    }

    (max_day, curve)
}

/// Evaluates all spatial, 4D temporal, DfMA, and custom rules across the project.
pub fn evaluate_constraints(
    entities: &[EngineeringEntity],
    cost: &CostSummaryReport,
    custom_rules: &[CustomRuleSpec],
) -> ConstraintEvaluationReport {
    let clashes = detect_clashes(entities);
    let hard_clashes = clashes
        .iter()
        .filter(|c| c.severity == "HARD_CLASH")
        .count();

    let invalid_bounds=entities.iter().filter(|e|!spatial::valid_bounds(e)).count();
    let (total_schedule_days, cash_flow_s_curve) = compute_5d_cash_flow(entities, cost);

    // Check unique MEP assembly groups for DfMA 40ft container envelope
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    for e in entities {
        if e.category.domain_group() == "MEP Modular" {
            *groups.entry(e.assembly_group.clone()).or_insert(0) += 1;
        }
    }
    let dfma_reports: Vec<DfmaEnvelopeReport> = groups
        .keys()
        .map(|g| check_dfma_transport_envelope(g, entities))
        .collect();

    let mut checks = Vec::new();

    // 1. Spatial clash assertion
    checks.push(ConstraintCheckResult {
        id: "chk-spatial-clash".into(),
        kind: "SPATIAL".into(),
        title: "Spatial interference / unresolved envelope candidate gate".into(),
        passed: hard_clashes == 0 && invalid_bounds==0,
        actual_value: format!("{hard_clashes} simultaneous interference/candidates; {invalid_bounds} invalid/stale extents"),
        threshold: "0 simultaneous interference or unresolved candidates".into(),
        message: if hard_clashes == 0 && invalid_bounds==0 {
            "No simultaneous overlap/candidate detected within supported geometry and supplied bounds; not universal clearance certification".into()
        } else {
            format!("{hard_clashes} actual/unresolved envelope overlaps; {invalid_bounds} invalid/stale extents require review")
        },
    });

    // 2. 4D predecessor sequence integrity check
    let by_id: HashMap<Uuid, &EngineeringEntity> = entities.iter().map(|e| (e.id, e)).collect();
    let mut pred_violations = 0usize;
    for e in entities {
        for pred_id in &e.time.predecessors {
            if let Some(p) = by_id.get(pred_id) {
                if i64::from(e.time.start_day) < i64::from(p.time.end_day) + i64::from(e.time.lag_days) {
                    pred_violations += 1;
                }
            } else { pred_violations += 1; }
        }
    }
    checks.push(ConstraintCheckResult {
        id: "chk-4d-sequence".into(),
        kind: "TEMPORAL_4D".into(),
        title: "4D Predecessor & Lag Schedule Integrity".into(),
        passed: pred_violations == 0,
        actual_value: format!("{pred_violations} sequence violations ({total_schedule_days} days)"),
        threshold: "0 violations".into(),
        message: if pred_violations == 0 {
            "All 4D construction/assembly dependencies satisfied".into()
        } else {
            format!("{pred_violations} tasks start before predecessor completion + lag")
        },
    });

    // 3. DfMA envelope checks
    for rep in &dfma_reports {
        checks.push(ConstraintCheckResult {
            id: format!("chk-dfma-{}", rep.assembly_group),
            kind: "DFMA".into(),
            title: format!("DfMA ISO 40ft HC Transport Check: {}", rep.assembly_group),
            passed: rep.fits_40ft_hc_container,
            actual_value: format!(
                "{} x {} x {} mm",
                rep.envelope_length_mm, rep.envelope_width_mm, rep.envelope_height_mm
            ),
            threshold: "<= 12032 x 2352 x 2698 mm".into(),
            message: rep.notes.clone(),
        });
    }

    // 4. Explicit project-configured thresholds. Unsupported, duplicate,
    // unit-mismatched and evidence-free rules are never evaluated as zero.
    let mut ids=std::collections::BTreeMap::new();for r in custom_rules{*ids.entry(r.id.as_str()).or_insert(0usize)+=1;}
    let draft_entities=entities.iter().any(|e|!e.classification.is_classified());
    let carbon_threshold=cost.carbon_threshold_tco2e();
    for r in custom_rules.iter().filter(|r|r.enabled){
        let invalid=if ids.get(r.id.as_str()).copied().unwrap_or(0)!=1{Some("duplicate project rule ID".to_owned())}
          else if let Err(e)=r.validate(){Some(e)}
          else if r.metric=="grand_total_incl_tax"&&r.unit!=cost.currency.code(){Some(format!("rule currency {} differs from valuation currency {}; review required",r.unit,cost.currency.code()))}
          else{None};
        let threshold=format!("<= {} {}",r.max_limit,r.unit);
        if let Some(message)=invalid{
            checks.push(ConstraintCheckResult{id:r.id.clone(),kind:"CUSTOM_INVALID".into(),title:r.title.clone(),passed:false,actual_value:"Not evaluated".into(),threshold,message});continue
        }
        let actual=match r.metric.as_str(){
            "grand_total_incl_tax"=>cost.grand_total_incl_tax,
            "total_carbon_tco2e"=>carbon_threshold.unwrap_or(cost.total_embodied_carbon_tco2e),
            "max_duration_days"=>Decimal::from(total_schedule_days),
            "clash_count"=>Decimal::from(hard_clashes as u64),
            _=>unreachable!("metric validated above"),
        };
        let empty=entities.is_empty();
        let incomplete=empty||match r.metric.as_str(){
            "grand_total_incl_tax"=>draft_entities||cost.boq_lines.is_empty()||!cost.pricing_issues.is_empty(),
            "total_carbon_tco2e"=>draft_entities||carbon_threshold.is_none(),
            "clash_count"=>invalid_bounds>0,
            _=>false,
        };
        let passed=!incomplete&&actual<=r.max_limit;
        let message=if empty{"No model entities; threshold not verified".into()}
          else if incomplete{match r.metric.as_str(){
              "total_carbon_tco2e"=>"Incomplete measurement/material carbon basis; cannot verify threshold".into(),
              "grand_total_incl_tax"=>"Incomplete material/pricing basis; cannot verify threshold".into(),
              _=>"Incomplete geometry bounds; cannot verify threshold".into(),
          }}
          else if passed{"Within custom engineering threshold".into()}
          else{format!("Exceeded limit by {}",(actual-r.max_limit).normalize())};
        let actual_value=if r.metric=="total_carbon_tco2e"&&carbon_threshold.is_none(){"Not evaluated".into()}
          else if incomplete{format!("{actual} {} (partial; basis unconfirmed)",r.unit)}
          else if r.metric=="total_carbon_tco2e"{format!("{} {}",actual.normalize(),r.unit)}else{format!("{actual} {}",r.unit)};
        checks.push(ConstraintCheckResult{id:r.id.clone(),kind:"CUSTOM".into(),title:r.title.clone(),passed,actual_value,threshold,message});
    }

    let all_passed = checks.iter().all(|c| c.passed);

    ConstraintEvaluationReport {
        clashes,
        dfma_reports,
        cash_flow_s_curve,
        total_schedule_days,
        checks,
        all_passed,
    }
}
