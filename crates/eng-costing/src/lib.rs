#![deny(clippy::float_arithmetic)]

//! Pluggable Multi-Standard Costing & BOQ Engine (Zero-Float `rust_decimal::Decimal`).
//!
//! Default Standard Pack: International RICS NRM1/NRM2/NRM3 + CBS (`rics-nrm-intl`).
//! Hot-swappable Optional Packs (Phase 4 ready):
//!   - `cn-gb50500` (China Bill of Quantities Standard)
//!   - `us-csi-masterformat` (North America CSI MasterFormat)
//!
//! Includes configurable Multi-Level Cost Roll-up:
//!   Direct BOQ (L/M/P/S) + Indirects/Preliminaries (including 4D duration-linked) +
//!   Overheads + Testing & Inspection + Risk & Contingency (P50/P80/P90) +
//!   Provisional Sums + Profit + VAT/Tax + Custom Fee Items + 6D Carbon & NRM3 OPEX!

use eng_core::{Currency, FxRates};
use eng_props::PropertyLibrary;
use eng_qto::QtoReport;
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeeBasis {
    PercentOfDirect,
    PercentOfSubtotal,
    FixedAmount,
    /// Multiplies `rate_value` by project 4D schedule duration in days!
    PerScheduleDay,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostFeeItem {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String, // "Indirects", "Overheads", "Testing", "Risk", "Provisional", "Profit", "Tax", "Custom"
    pub basis: FeeBasis,
    pub value: Decimal, // percentage (e.g. 12.0 = 12%) or fixed USD amount or USD/day
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostingConfig {
    pub standard_pack_id: String, // "rics-nrm-intl" | "cn-gb50500" | "us-csi-masterformat"
    pub display_currency: Currency,
    #[serde(default)]
    pub follow_schedule: bool,
    pub schedule_duration_days: i32,
    pub fee_items: Vec<CostFeeItem>,
}

impl Default for CostingConfig {
    fn default() -> Self {
        Self::for_standard("rics-nrm-intl", Currency::USD, 180)
    }
}

impl CostingConfig {
    pub fn switch_standard(&mut self, id: &str) {
        let linked = self.follow_schedule;
        *self = Self::for_standard(id, self.display_currency, self.schedule_duration_days);
        self.follow_schedule = linked;
    }
    pub fn billing_days(&self, qto: &QtoReport) -> i32 {
        if self.follow_schedule {
            qto.schedule_days
        } else {
            self.schedule_duration_days.max(1)
        }
    }

    pub fn for_standard(pack_id: &str, currency: Currency, duration_days: i32) -> Self {
        let fee_items = match pack_id {
            "cn-gb50500" => vec![
                CostFeeItem {
                    id: "fee-measures".into(),
                    code: "CN-CS-01".into(),
                    name: "措施项目费 (Measures / Indirects)".into(),
                    category: "Indirects".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(8.5),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-overhead".into(),
                    code: "CN-GL-02".into(),
                    name: "企业管理费 (Corporate Overheads)".into(),
                    category: "Overheads".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(6.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-testing".into(),
                    code: "CN-JC-03".into(),
                    name: "试验检测与验收脚手架费 (Testing & Inspection)".into(),
                    category: "Testing".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(1.8),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-risk".into(),
                    code: "CN-FX-04".into(),
                    name: "风险包干费 (Risk Allowance)".into(),
                    category: "Risk".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(4.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-prov".into(),
                    code: "CN-ZL-05".into(),
                    name: "暂列金额 (Provisional Sums)".into(),
                    category: "Provisional".into(),
                    basis: FeeBasis::FixedAmount,
                    value: dec!(25000.00),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-profit".into(),
                    code: "CN-LR-06".into(),
                    name: "利润 (Profit)".into(),
                    category: "Profit".into(),
                    basis: FeeBasis::PercentOfSubtotal,
                    value: dec!(7.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-tax".into(),
                    code: "CN-SJ-07".into(),
                    name: "增值税 (VAT 9%)".into(),
                    category: "Tax".into(),
                    basis: FeeBasis::PercentOfSubtotal,
                    value: dec!(9.0),
                    enabled: true,
                },
            ],
            "us-csi-masterformat" => vec![
                CostFeeItem {
                    id: "fee-gencond".into(),
                    code: "CSI-01-GC".into(),
                    name: "Div 01 General Conditions (Time-Related)".into(),
                    category: "Indirects".into(),
                    basis: FeeBasis::PerScheduleDay,
                    value: dec!(650.00),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-overhead".into(),
                    code: "CSI-OH-02".into(),
                    name: "Home Office Overheads".into(),
                    category: "Overheads".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(7.5),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-testing".into(),
                    code: "CSI-01-45".into(),
                    name: "Quality Control, Commissioning & Testing".into(),
                    category: "Testing".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(2.5),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-risk".into(),
                    code: "CSI-CONT".into(),
                    name: "Design & Construction Contingency".into(),
                    category: "Risk".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(6.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-prov".into(),
                    code: "CSI-ALLW".into(),
                    name: "Owner Allowances / Provisional Sums".into(),
                    category: "Provisional".into(),
                    basis: FeeBasis::FixedAmount,
                    value: dec!(40000.00),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-profit".into(),
                    code: "CSI-FEE".into(),
                    name: "GC Fee / Profit".into(),
                    category: "Profit".into(),
                    basis: FeeBasis::PercentOfSubtotal,
                    value: dec!(8.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-tax".into(),
                    code: "CSI-TAX".into(),
                    name: "Sales / Commercial Tax (5%)".into(),
                    category: "Tax".into(),
                    basis: FeeBasis::PercentOfSubtotal,
                    value: dec!(5.0),
                    enabled: true,
                },
            ],
            // Default: International RICS NRM1 / NRM2 / NRM3 + CBS
            _ => vec![
                CostFeeItem {
                    id: "fee-prelim".into(),
                    code: "NRM2-01.PRELIM".into(),
                    name: "Main Contractor's Preliminaries / Indirects (4D Time-Linked)".into(),
                    category: "Indirects".into(),
                    basis: FeeBasis::PerScheduleDay,
                    value: dec!(550.00),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-overhead".into(),
                    code: "NRM2-02.OH".into(),
                    name: "Main Contractor's Overheads (管理费)".into(),
                    category: "Overheads".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(6.5),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-testing".into(),
                    code: "NRM2-03.TEST".into(),
                    name: "Testing, NDT & Commissioning (试验检测费)".into(),
                    category: "Testing".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(2.2),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-risk".into(),
                    code: "NRM2-04.RISK".into(),
                    name: "Risk Allowance & Contingency (风险费)".into(),
                    category: "Risk".into(),
                    basis: FeeBasis::PercentOfDirect,
                    value: dec!(5.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-prov".into(),
                    code: "NRM2-05.PROV".into(),
                    name: "Provisional Sums (暂列金)".into(),
                    category: "Provisional".into(),
                    basis: FeeBasis::FixedAmount,
                    value: dec!(35000.00),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-profit".into(),
                    code: "NRM2-06.PROFIT".into(),
                    name: "Main Contractor's Profit (利润)".into(),
                    category: "Profit".into(),
                    basis: FeeBasis::PercentOfSubtotal,
                    value: dec!(8.0),
                    enabled: true,
                },
                CostFeeItem {
                    id: "fee-vat".into(),
                    code: "NRM2-07.VAT".into(),
                    name: "VAT / Value Added Tax (15% GCC / International)".into(),
                    category: "Tax".into(),
                    basis: FeeBasis::PercentOfSubtotal,
                    value: dec!(15.0),
                    enabled: true,
                },
            ],
        };

        Self {
            standard_pack_id: pack_id.to_string(),
            display_currency: currency,
            follow_schedule: false,
            schedule_duration_days: duration_days,
            fee_items,
        }
    }
}

/// Pluggable Costing Standard Plugin SPI Trait.
pub trait CostingStandardPlugin {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn region(&self) -> &'static str;
    fn map_section_code(&self, nrm_section: &str) -> String;
    fn regional_rate_multiplier(&self) -> Decimal;
}

pub struct RicsNrmIntlPlugin;
impl CostingStandardPlugin for RicsNrmIntlPlugin {
    fn id(&self) -> &'static str {
        "rics-nrm-intl"
    }
    fn display_name(&self) -> &'static str {
        "RICS NRM1/NRM2/NRM3 International Standard"
    }
    fn region(&self) -> &'static str {
        "International (UK / GCC / Global EPC)"
    }
    fn map_section_code(&self, nrm_section: &str) -> String {
        nrm_section.to_string()
    }
    fn regional_rate_multiplier(&self) -> Decimal {
        dec!(1.00)
    }
}

pub struct ChinaGb50500Plugin;
impl CostingStandardPlugin for ChinaGb50500Plugin {
    fn id(&self) -> &'static str {
        "cn-gb50500"
    }
    fn display_name(&self) -> &'static str {
        "GB50500 中国建设工程工程量清单计价规范 (Optional Pack)"
    }
    fn region(&self) -> &'static str {
        "China"
    }
    fn map_section_code(&self, nrm_section: &str) -> String {
        if nrm_section.starts_with("NRM2-05") {
            "010101001 土石方工程".into()
        } else if nrm_section.starts_with("NRM2-11") {
            "010502001 混凝土及钢筋混凝土工程".into()
        } else if nrm_section.starts_with("NRM2-14") {
            "011201001 墙柱面围护保温工程".into()
        } else if nrm_section.starts_with("NRM2-15") {
            "010602001 钢结构与模块化框架工程".into()
        } else if nrm_section.starts_with("NRM2-38") {
            "030401001 机电安装与管道风管工程".into()
        } else {
            format!("0199-{}", nrm_section)
        }
    }
    fn regional_rate_multiplier(&self) -> Decimal {
        dec!(0.78) // Regional cost index vs international baseline
    }
}

pub struct UsCsiMasterFormatPlugin;
impl CostingStandardPlugin for UsCsiMasterFormatPlugin {
    fn id(&self) -> &'static str {
        "us-csi-masterformat"
    }
    fn display_name(&self) -> &'static str {
        "CSI MasterFormat / UniFormat (Optional Pack)"
    }
    fn region(&self) -> &'static str {
        "North America"
    }
    fn map_section_code(&self, nrm_section: &str) -> String {
        if nrm_section.starts_with("NRM2-05") {
            "Div 31 20 00 Earth Moving".into()
        } else if nrm_section.starts_with("NRM2-11") {
            "Div 03 30 00 Cast-in-Place Concrete".into()
        } else if nrm_section.starts_with("NRM2-14") {
            "Div 07 42 13 Insulated Metal Wall Panels".into()
        } else if nrm_section.starts_with("NRM2-15") {
            "Div 05 12 00 Structural Steel Framing".into()
        } else if nrm_section.starts_with("NRM2-38") {
            "Div 23 21 00 Hydronic Piping & HVAC / Div 26".into()
        } else {
            format!("Div 01 {}", nrm_section)
        }
    }
    fn regional_rate_multiplier(&self) -> Decimal {
        dec!(1.15)
    }
}

pub fn resolve_plugin(pack_id: &str) -> Box<dyn CostingStandardPlugin> {
    match pack_id {
        "cn-gb50500" => Box::new(ChinaGb50500Plugin),
        "us-csi-masterformat" => Box::new(UsCsiMasterFormatPlugin),
        _ => Box::new(RicsNrmIntlPlugin),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandardPackMeta {
    pub id: String,
    pub name: String,
    pub region: String,
}

pub fn available_standard_packs() -> Vec<StandardPackMeta> {
    let packs: Vec<Box<dyn CostingStandardPlugin>> = vec![
        Box::new(RicsNrmIntlPlugin),
        Box::new(ChinaGb50500Plugin),
        Box::new(UsCsiMasterFormatPlugin),
    ];
    packs
        .into_iter()
        .map(|p| StandardPackMeta {
            id: p.id().to_string(),
            name: p.display_name().to_string(),
            region: p.region().to_string(),
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricedBoqLine {
    pub line_id: String,
    pub entity_id: Uuid,
    pub entity_name: String,
    pub pbs_code: String,
    pub cbs_code: String,
    pub standard_section: String,
    pub description: String,
    pub unit: String,
    pub billable_quantity: Decimal,
    #[serde(default)]
    pub wastage_pct: Decimal,
    pub labor_unit_rate: Decimal,
    pub material_unit_rate: Decimal,
    pub plant_unit_rate: Decimal,
    pub subcontract_unit_rate: Decimal,
    pub composite_unit_rate: Decimal,
    pub line_total: Decimal,
    pub embodied_carbon_kgco2e: Decimal,
    pub nrm3_30yr_opex: Decimal,
    pub formula_audit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluatedFeeLine {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub basis_label: String,
    pub amount: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskConfidenceBand {
    pub p50_estimate: Decimal,
    pub p80_estimate: Decimal,
    pub p90_estimate: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostSummaryReport {
    pub standard_pack_id: String,
    pub standard_pack_name: String,
    pub currency: Currency,
    pub currency_symbol: String,
    pub boq_lines: Vec<PricedBoqLine>,
    pub cbs_rollup: BTreeMap<String, Decimal>,
    pub direct_cost_total: Decimal,
    pub fee_lines: Vec<EvaluatedFeeLine>,
    pub indirect_and_fees_total: Decimal,
    pub grand_total_excl_tax: Decimal,
    pub tax_total: Decimal,
    pub grand_total_incl_tax: Decimal,
    pub risk_band: RiskConfidenceBand,
    pub total_embodied_carbon_tco2e: Decimal,
    pub total_nrm3_30yr_opex: Decimal,
    pub whole_life_cost_30yr: Decimal,
    #[serde(default)]
    pub pricing_issues: Vec<String>,
}

pub fn evaluate_costing(
    qto: &QtoReport,
    prop_lib: &PropertyLibrary,
    config: &CostingConfig,
    fx: &FxRates,
) -> CostSummaryReport {
    let plugin = resolve_plugin(&config.standard_pack_id);
    let mult = plugin.regional_rate_multiplier();
    let cur = config.display_currency;

    let mut boq_lines = Vec::new();
    let mut cbs_rollup: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut direct_total = Decimal::ZERO;
    let mut total_carbon_kg = Decimal::ZERO;
    let mut total_opex_30yr = Decimal::ZERO;
    let mut pricing_issues=qto.material_issues.clone();
    pricing_issues.extend(qto.geometry_issues.clone());

    for q in &qto.lines {
        let profile=prop_lib.get(&q.property_id).filter(|p|p.validate().is_ok());
        let Some(prof)=profile else{
            pricing_issues.push(format!("{} / {}: missing or invalid material, excluded from priced subtotal",q.entity_name,q.line_id));continue;
        };
        if q.subitem_rate_override.is_none() && prof.cost.unit!=q.unit{
            pricing_issues.push(format!("{} / {}: CBS unit {} vs material rate/carbon unit {}, not priced",q.entity_name,q.line_id,q.unit,prof.cost.unit));continue;
        }
        let (l_r,m_r,p_r,s_r,src_cur,carbon_factor,opex_pct)=
        if let Some(ov)=q.subitem_rate_override {
            (ov*dec!(0.40),ov*dec!(0.40),ov*dec!(0.10),ov*dec!(0.10),Currency::USD,dec!(12.0),dec!(0.5))
        }else{(prof.cost.labor_rate,prof.cost.material_rate,prof.cost.plant_rate,prof.cost.subcontract_rate,prof.cost.currency,prof.carbon.embodied_carbon_kgco2e_per_unit,prof.carbon.annual_maintenance_pct)};

        let labor = fx.convert(l_r * mult, src_cur, cur);
        let mat = fx.convert(m_r * mult, src_cur, cur);
        let plant = fx.convert(p_r * mult, src_cur, cur);
        let sub = fx.convert(s_r * mult, src_cur, cur);
        let comp = (labor + mat + plant + sub)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        let line_total = (q.billable_quantity * comp)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

        // Commercial overrides never substitute for the original measured/material allowance carbon estimate.
        let carbon_quantity=q.model_billable_quantity.unwrap_or(q.billable_quantity);
        let carbon_kg = (carbon_quantity * carbon_factor)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        // NRM3 30-year OPEX estimate = CAPEX * (annual_maint_pct / 100) * 30
        let opex_30 = (line_total * (opex_pct / dec!(100)) * Decimal::from(30))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

        direct_total += line_total;
        total_carbon_kg += carbon_kg;
        total_opex_30yr += opex_30;

        // Rollup by top-level CBS prefix (e.g. "CBS-02")
        let top_cbs = q
            .cbs_code
            .split('.')
            .next()
            .unwrap_or(&q.cbs_code)
            .to_string();
        *cbs_rollup.entry(top_cbs).or_insert(Decimal::ZERO) += line_total;

        boq_lines.push(PricedBoqLine {
            line_id: q.line_id.clone(),
            entity_id: q.entity_id,
            entity_name: q.entity_name.clone(),
            pbs_code: q.pbs_code.clone(),
            cbs_code: q.cbs_code.clone(),
            standard_section: plugin.map_section_code(&q.nrm_section),
            description: q.description.clone(),
            unit: q.unit.clone(),
            billable_quantity: q.billable_quantity,
            wastage_pct: q.wastage_pct,
            labor_unit_rate: labor,
            material_unit_rate: mat,
            plant_unit_rate: plant,
            subcontract_unit_rate: sub,
            composite_unit_rate: comp,
            line_total,
            embodied_carbon_kgco2e: carbon_kg,
            nrm3_30yr_opex: opex_30,
            formula_audit: format!("{} | pricing basis: {} {} x rate {} {} / {} x regional/FX; carbon estimate basis {} {} (original measured quantity/material allowance; not physical product EPD) x factor {} kgCO2e/{}; {}",q.formula_audit,q.billable_quantity,q.unit, l_r+m_r+p_r+s_r,src_cur.code(),q.unit,carbon_quantity,q.unit,carbon_factor,q.unit,if q.subitem_rate_override.is_some(){"ESTIMATED composite recipe assumption, not product EPD"}else{prof.source_description()}),
        });
    }

    // Evaluate multi-level fee items in strict order: Direct -> Indirect/OH/Test/Risk/Prov -> Profit -> Tax
    let mut fee_lines = Vec::new();
    let mut running_subtotal = direct_total;
    let mut non_tax_fees = Decimal::ZERO;
    let mut tax_total = Decimal::ZERO;

    for fee in &config.fee_items {
        if !fee.enabled {
            continue;
        }
        let (amt, basis_label) = match fee.basis {
            FeeBasis::PercentOfDirect => (
                (direct_total * fee.value / dec!(100))
                    .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
                format!("{}% of Direct BOQ", fee.value),
            ),
            FeeBasis::PercentOfSubtotal => (
                (running_subtotal * fee.value / dec!(100))
                    .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
                format!("{}% of Running Subtotal", fee.value),
            ),
            FeeBasis::FixedAmount => (
                fx.convert(fee.value, Currency::USD, cur),
                "Fixed Provisional / Lump Sum".to_string(),
            ),
            FeeBasis::PerScheduleDay => {
                let day_rate = fx.convert(fee.value, Currency::USD, cur);
                let days = Decimal::from(config.billing_days(qto));
                (
                    (day_rate * days)
                        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
                    format!(
                        "{} {}/day x {} days",
                        day_rate,
                        cur.code(),
                        config.billing_days(qto)
                    ),
                )
            }
        };

        if fee.category == "Tax" {
            tax_total += amt;
        } else {
            non_tax_fees += amt;
            running_subtotal += amt;
        }

        fee_lines.push(EvaluatedFeeLine {
            id: fee.id.clone(),
            code: fee.code.clone(),
            name: fee.name.clone(),
            category: fee.category.clone(),
            basis_label,
            amount: amt,
        });
    }

    let grand_excl = (direct_total + non_tax_fees)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let grand_incl =
        (grand_excl + tax_total).round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

    // Deterministic P50/P80/P90 probabilistic risk confidence band (zero-float Decimal)
    let risk_band = RiskConfidenceBand {
        p50_estimate: grand_incl,
        p80_estimate: (grand_incl * dec!(1.065))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        p90_estimate: (grand_incl * dec!(1.125))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
    };

    let carbon_tco2e = (total_carbon_kg / dec!(1000))
        .round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero);

    CostSummaryReport {
        standard_pack_id: plugin.id().to_string(),
        standard_pack_name: plugin.display_name().to_string(),
        currency: cur,
        currency_symbol: cur.symbol().to_string(),
        boq_lines,
        cbs_rollup,
        direct_cost_total: direct_total
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        fee_lines,
        indirect_and_fees_total: non_tax_fees
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        grand_total_excl_tax: grand_excl,
        tax_total: tax_total.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        grand_total_incl_tax: grand_incl,
        risk_band,
        total_embodied_carbon_tco2e: carbon_tco2e,
        total_nrm3_30yr_opex: total_opex_30yr
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        pricing_issues,
        whole_life_cost_30yr: (grand_incl + total_opex_30yr)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
    }
}

/// Exports the full priced BOQ & cost roll-up as Excel-ready CSV (UTF-8 BOM).
pub fn export_boq_csv(report: &CostSummaryReport) -> String {
    export_boq_csv_with_notes(report, |_| Default::default())
}

pub fn export_boq_csv_with_notes(
    report: &CostSummaryReport,
    notes: impl Fn(Uuid) -> [String; 3],
) -> String {
    fn quote(v: &str) -> String {
        let prefix = if v.trim_start().starts_with(['=', '+', '-', '@']) {
            "'"
        } else {
            ""
        };
        format!("\"{prefix}{}\"", v.replace('"', "\"\""))
    }
    let mut out=String::from("\u{FEFF}LineID,PBS_Code,CBS_Code,Standard_Section,Entity,Description,Unit,Billable_Qty,Labor_Rate,Material_Rate,Plant_Rate,Subcontract_Rate,Composite_Rate,Line_Total,Carbon_kgCO2e,NRM3_30yr_OPEX,Audit_Formula,No,损耗率%,备品备件,标签,自定义\n");
    for (i, l) in report.boq_lines.iter().enumerate() {
        let mut row = vec![
            quote(&l.line_id),
            quote(&l.pbs_code),
            quote(&l.cbs_code),
            quote(&l.standard_section),
            quote(&l.entity_name),
            quote(&l.description),
            quote(&l.unit),
        ];
        row.extend(
            [
                l.billable_quantity,
                l.labor_unit_rate,
                l.material_unit_rate,
                l.plant_unit_rate,
                l.subcontract_unit_rate,
                l.composite_unit_rate,
                l.line_total,
                l.embodied_carbon_kgco2e,
                l.nrm3_30yr_opex,
            ]
            .map(|v| v.to_string()),
        );
        row.push(quote(&l.formula_audit));
        row.push((i + 1).to_string());
        row.push(l.wastage_pct.to_string());
        row.extend(notes(l.entity_id).map(|v| quote(&v)));
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out.push_str(&format!(
        "\n\"SUMMARY\",\"\",\"\",\"{}\",\"\",\"\",\"{}\",\"\",\"\",\"\",\"\",\"\",\"\",{},\"\",\"\",\"\",,,,,\n",
        if report.pricing_issues.is_empty(){"DIRECT BOQ TOTAL"}else{"DIRECT BOQ SUBTOTAL - INCOMPLETE"},
        report.currency.code(),
        report.direct_cost_total
    ));
    for f in &report.fee_lines {
        out.push_str(&format!(
            "\"FEE\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"\",\"\",\"\",\"\",\"\",\"\",{},\"\",\"\",\"\",,,,,\n",
            f.code, f.category, f.name, f.category, f.basis_label, report.currency.code(), f.amount
        ));
    }
    out.push_str(&format!(
        "\"GRAND_TOTAL\",\"\",\"\",\"{}\",\"\",\"\",\"{}\",\"\",\"\",\"\",\"\",\"\",\"\",{},{},{},\"P80={} / P90={}\",,,,,\n",
        if report.pricing_issues.is_empty(){"TOTAL INCL TAX"}else{"PARTIAL TOTAL INCL TAX - INCOMPLETE"},
        report.currency.code(),
        report.grand_total_incl_tax,
        report.total_embodied_carbon_tco2e,
        report.total_nrm3_30yr_opex,
        report.risk_band.p80_estimate,
        report.risk_band.p90_estimate
    ));
    for issue in &report.pricing_issues {out.push_str(&format!("\n\"INCOMPLETE\",\"{}\"\n",issue.replace('"',"'")));}
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eng_bim::{EngineeringEntity, EntityCategory, ParametricBindings, TimeConstraint};
    use eng_core::{ExactDimension3D, FixedPoint3D};
    use eng_qto::run_qto;
    use eng_tags::{CbsTag, PbsTag, RibaStage, TagClassification};

    #[test]
    fn costing_switches_standards_and_computes_exact_decimals() {
        let lib = PropertyLibrary::default();
        let ent = EngineeringEntity {
            id: Uuid::new_v4(),
            name: "Col-1".into(),
            assembly_group: "Bldg".into(),
            storey: "L01".into(),
            category: EntityCategory::BimColumn,
            origin: FixedPoint3D::ORIGIN,
            dims: ExactDimension3D::from_mm(500, 500, 4000), // 1.0 m3 exact
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Classified {
                pbs: PbsTag::new(
                    "EPC",
                    RibaStage::S4TechnicalDesign,
                    "L01",
                    "Ss_20_10_75_15",
                    "STR",
                    1,
                    "Col",
                )
                .unwrap(),
                cbs: CbsTag::new(
                    "rics-nrm-intl",
                    "CBS-02.1.1",
                    "NRM2-11.1.1",
                    "RC Column",
                    "m3",
                    Some("rc_column_composite"),
                )
                .unwrap(),
            },
            property_id: Some("mat-concrete-c35".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint::default(),
            locked_by: None,
            color_hex: "#cbd5e1".into(),
        };
        let qto = run_qto(&[ent], &lib);
        assert_eq!(qto.lines.len(), 1); // Concrete main only; unverified composite assumptions are blocked
        assert!(qto.geometry_issues.iter().any(|i|i.contains("composite recipe")));

        let fx = FxRates::default();
        let intl = evaluate_costing(
            &qto,
            &lib,
            &CostingConfig::for_standard("rics-nrm-intl", Currency::SAR, 100),
            &fx,
        );
        let cn = evaluate_costing(
            &qto,
            &lib,
            &CostingConfig::for_standard("cn-gb50500", Currency::CNY, 100),
            &fx,
        );

        assert!(intl.grand_total_incl_tax > Decimal::ZERO);
        assert!(cn.grand_total_incl_tax > Decimal::ZERO);
        assert!(cn.boq_lines[0].standard_section.contains("010502001"));
    }
}
