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
//!   Overheads + Testing & Inspection + Risk & Contingency (legacy fixed uplifts) +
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
pub mod fees;
pub mod pricing;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeeBasis {
    PercentOfDirect,
    /// Non-tax: direct plus prior enabled non-tax fees. Tax: direct plus all enabled non-tax fees.
    PercentOfSubtotal,
    /// Explicit, auditable dependency list. Optional direct BOQ inclusion; no implicit amounts.
    PercentOfSelected { include_direct:bool, fee_ids:Vec<String> },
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
    #[serde(default,skip_serializing_if="Option::is_none")] pub pricing_basis:Option<pricing::PricingBasis>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub quantity_precision:Option<eng_qto::precision::Policy>,
}

impl Default for CostingConfig {
    fn default() -> Self {
        Self::for_standard("rics-nrm-intl", Currency::USD, 180)
    }
}

impl CostingConfig {
    pub fn switch_standard(&mut self, id: &str) {
        // Standard mapping/multiplier and project-specific fee/tax rules are
        // independent. A standard switch never silently replaces agreed fees.
        if self.pricing_basis.is_none(){self.pricing_basis=Some(self.effective_pricing_basis());}
        self.standard_pack_id=id.to_owned();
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
            pricing_basis:Some(pricing::PricingBasis::default()),quantity_precision:None,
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
        "NRM-inspired legacy internal estimate (not a verified NRM2 BQ)"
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
    #[serde(default)] pub source_currency:Option<Currency>,
    #[serde(default)] pub source_composite_rate:Option<Decimal>,
    #[serde(default)] pub project_rate_factor:Option<Decimal>,
    #[serde(default)] pub applied_cross_rate:Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluatedFeeLine {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub basis_label: String,
    pub amount: Decimal,
    #[serde(default)] pub base_amount:Option<Decimal>,
    #[serde(default)] pub dependency_ids:Vec<String>,
    #[serde(default)] pub includes_direct:bool,
    #[serde(default)] pub configured_value:Decimal,
    #[serde(default)] pub billing_days:Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarbonEstimateLine{
    pub line_id:String,pub entity_id:Uuid,pub entity_name:String,pub unit:String,
    pub original_quantity_with_allowance:Decimal,pub factor_kgco2e_per_unit:Decimal,
    pub carbon_kgco2e:Decimal,pub source:String,
    #[serde(default,skip_serializing_if="Option::is_none")] pub authority:Option<eng_props::carbon_source::Evidence>,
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
    #[serde(default)] pub pricing_basis:Option<pricing::PricingBasis>,
    #[serde(default)] pub carbon_lines:Vec<CarbonEstimateLine>,
    #[serde(default)] pub carbon_issues:Vec<String>,
}

impl CostSummaryReport {
    /// Source authority is separate from availability of an estimated numeric amount.
    pub fn carbon_authority_complete(&self)->bool{
        !self.carbon_lines.is_empty()&&self.carbon_issues.is_empty()&&self.carbon_lines.iter().all(|l|l.authority.is_some())
    }
    pub fn carbon_authority_issues(&self)->Vec<String>{
        self.carbon_lines.iter().filter(|l|l.authority.is_none()).map(|l|format!("{} / {}: no verified applicable A1-A3 source; estimate only",l.entity_name,l.line_id)).collect()
    }
    /// Threshold basis: source quantities and factors as used by the carbon
    /// estimate, before rounding kg lines or the displayed tonne subtotal.
    /// This does not change quantity policy, price/VO history or EPD scope.
    pub fn carbon_threshold_tco2e(&self) -> Option<Decimal> {
        if self.carbon_lines.is_empty() || !self.carbon_issues.is_empty() { return None; }
        let kg = self.carbon_lines.iter().try_fold(Decimal::ZERO, |sum, line| {
            if line.original_quantity_with_allowance < Decimal::ZERO || line.factor_kgco2e_per_unit < Decimal::ZERO { return None; }
            sum.checked_add(line.original_quantity_with_allowance.checked_mul(line.factor_kgco2e_per_unit)?)
        })?;
        kg.checked_div(dec!(1000))
    }
}

pub fn evaluate_costing(
    qto: &QtoReport,
    prop_lib: &PropertyLibrary,
    config: &CostingConfig,
    fx: &FxRates,
) -> CostSummaryReport {
    let plugin = resolve_plugin(&config.standard_pack_id);
    let basis=config.effective_pricing_basis();
    let mult=basis.factor;
    let effective_fx=basis.fx_rates.as_ref().unwrap_or(fx);
    let cur = config.display_currency;

    let mut boq_lines = Vec::new();
    let mut cbs_rollup: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut direct_total = Decimal::ZERO;
    let mut total_carbon_kg = Decimal::ZERO;
    let mut total_opex_30yr = Decimal::ZERO;
    let mut pricing_issues=qto.material_issues.clone();
    pricing_issues.extend(qto.geometry_issues.clone());
    let mut carbon_issues=pricing_issues.clone();carbon_issues.extend(qto.carbon_basis_issues.clone());pricing_issues.extend(qto.pricing_basis_issues.clone());let mut carbon_lines=Vec::new();
    let factor_ok=basis.validate_factor();
    if let Err(e)=&factor_ok{pricing_issues.push(e.clone());}
    if mult!=Decimal::ONE&&!basis.factor_confirmed{pricing_issues.push(format!("Unconfirmed project price factor {}",mult));}
    let fx_ok=basis.validate_fx();
    if let Err(e)=&fx_ok{pricing_issues.push(e.clone());}
    let mut cross_currency_used=false;
    let precision_valid=qto.precision.as_ref().map(|p|&p.policy)==config.quantity_precision.as_ref()&&config.quantity_precision.as_ref().is_none_or(|p|p.validate().is_ok());
    if !precision_valid{let msg="数量精度报告和计价政策不一致；未计价".to_owned();pricing_issues.push(msg.clone());carbon_issues.push(msg);}
    for q in &qto.lines {
        if !precision_valid{continue;}
        if config.quantity_precision.is_some()&&q.precision.as_ref().is_none_or(|p|p.charge_quantity!=q.billable_quantity||config.quantity_precision.as_ref().is_none_or(|v|v.id!=p.policy_id||v.revision!=p.policy_revision)){
            let msg=format!("{} / {}: 数量精度行与项目政策不一致；未计价",q.entity_name,q.line_id);pricing_issues.push(msg.clone());carbon_issues.push(msg);continue;
        }
        // Explicit external subitem carbon stays independent of price profile,
        // currency and fee graph. A missing factor is not treated as zero.
        let external=q.composite_trace.as_ref();
        if q.subitem_rate_override.is_some()||q.is_composite_subitem!=external.is_some(){let msg=format!("{} / {}: unverified composite pricing/carbon basis, excluded",q.entity_name,q.line_id);pricing_issues.push(msg.clone());carbon_issues.push(msg);continue;}
        let mut external_carbon=Decimal::ZERO;
        let mut carbon_basis_description=String::new();
        if let Some(t)=external{
            let main_carbon_current=prop_lib.get(&t.main_profile_id).is_some_and(|p|eng_qto::composite::carbon_hash(p)==t.main_carbon_sha256);
            if let Some(c)=t.carbon.as_ref().filter(|_|main_carbon_current){
                let qty=q.precision.as_ref().map_or(q.billable_quantity,|p|p.exact_allowance);
                external_carbon=if config.quantity_precision.is_some(){qty*c.factor_kgco2e_per_unit}else{(qty*c.factor_kgco2e_per_unit).round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero)};
                total_carbon_kg+=external_carbon;
                carbon_basis_description=format!("external evidenced quantity {} {} × {} kgCO2e/{}; factor evidence: {}; main carbon scope: {}",qty,q.unit,c.factor_kgco2e_per_unit,q.unit,c.evidence,t.carbon_boundary_evidence);
                carbon_lines.push(CarbonEstimateLine{line_id:q.line_id.clone(),entity_id:q.entity_id,entity_name:q.entity_name.clone(),unit:q.unit.clone(),original_quantity_with_allowance:qty,factor_kgco2e_per_unit:c.factor_kgco2e_per_unit,carbon_kgco2e:external_carbon,source:carbon_basis_description.clone(),authority:None});
            }else{
                let reason=if !main_carbon_current{"主项碳边界已变化；独立碳待重新复核"}else{t.carbon_reason.as_deref().unwrap_or("子项独立碳因子或依据缺失")};
                carbon_issues.push(format!("{} / {}: {reason}",q.entity_name,q.line_id));
                carbon_basis_description=format!("UNKNOWN external carbon: {reason}");
            }
            if prop_lib.get(&t.main_profile_id).is_none_or(|p|eng_qto::composite::price_hash(p)!=t.main_price_sha256){pricing_issues.push(format!("{} / {}: 主项价格边界已变化；独立子项待重新复核",q.entity_name,q.line_id));continue;}
            if t.price.is_none(){pricing_issues.push(format!("{} / {}: 子项价格依据缺失，未计价",q.entity_name,q.line_id));continue;}
        }
        let profile=prop_lib.get(&q.property_id).filter(|p|p.validate().is_ok());
        let Some(prof)=profile else{
            let msg=format!("{} / {}: missing or invalid material, excluded from priced subtotal",q.entity_name,q.line_id);pricing_issues.push(msg.clone());if external.is_none(){carbon_issues.push(msg);}continue;
        };
        if prof.cost.unit!=q.unit{
            let msg=format!("{} / {}: CBS unit {} vs material rate/carbon unit {}, not priced",q.entity_name,q.line_id,q.unit,prof.cost.unit);pricing_issues.push(msg.clone());if external.is_none(){carbon_issues.push(msg);}continue;
        }
        if let Some(t)=external{let p=t.price.as_ref().unwrap();
            if p.profile_id!=prof.id||p.profile_sha256!=eng_qto::composite::price_hash(prof){pricing_issues.push(format!("{} / {}: 子项价格档案已变更，待重新复核",q.entity_name,q.line_id));continue;}
        }
        let (l_r,m_r,p_r,s_r,src_cur,carbon_factor,opex_pct)=(prof.cost.labor_rate,prof.cost.material_rate,prof.cost.plant_rate,prof.cost.subcontract_rate,prof.cost.currency,prof.carbon.embodied_carbon_kgco2e_per_unit,prof.carbon.annual_maintenance_pct);
        let carbon_kg=if external.is_some(){external_carbon}else{
            // The SYKE source is material-stage only. Its quantity is installed
            // physical material, not commercial deduction/waste (A5 is separate).
            let authority=eng_props::carbon_source::evidence(prof).and_then(|e| {
                let v=qto.measurement_traces.iter().find(|t|t.entity_id==q.entity_id)?.physical_net_volume_m3?;
                let qty=if q.unit=="kg"{v.checked_mul(prof.physical.density_kg_m3)?}else if q.unit=="m3"{v}else{return None};
                if qty<=Decimal::ZERO{return None;}Some((e,qty))
            });
            let carbon_quantity=authority.as_ref().map(|(_,qty)|*qty).unwrap_or_else(||q.model_billable_quantity.unwrap_or(q.billable_quantity));
            let carbon_kg=if authority.is_some()||config.quantity_precision.is_some(){carbon_quantity*carbon_factor}else{(carbon_quantity*carbon_factor).round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero)};
            total_carbon_kg+=carbon_kg;
            let source=authority.as_ref().map(|(e,_)|format!("{} / {} / {} / {} / {} / installed physical material; {}",e.publisher,e.dataset_version,e.resource_id,e.resource_version,e.module,e.report_url)).unwrap_or_else(||format!("Estimate only, authority unverified: {}",prof.source_description()));
            carbon_basis_description=format!("{} {} × {} kgCO2e/{}; source: {}; not verified product EPD",carbon_quantity,q.unit,carbon_factor,q.unit,source);
            carbon_lines.push(CarbonEstimateLine{line_id:q.line_id.clone(),entity_id:q.entity_id,entity_name:q.entity_name.clone(),unit:q.unit.clone(),original_quantity_with_allowance:carbon_quantity,factor_kgco2e_per_unit:carbon_factor,carbon_kgco2e:carbon_kg,source,authority:authority.map(|(e,_)|e)});
            carbon_kg
        };
        if let Some(reason)=q.precision.as_ref().and_then(|p|p.price_reason.as_ref()){pricing_issues.push(format!("{} / {}: {reason}",q.entity_name,q.line_id));continue;}
        if factor_ok.is_err(){pricing_issues.push(format!("{} / {}: invalid project rate factor, not priced",q.entity_name,q.line_id));continue;}
        if src_cur!=cur{cross_currency_used=true;if fx_ok.is_err(){pricing_issues.push(format!("{} / {}: invalid project FX basis, not priced",q.entity_name,q.line_id));continue;}}
        let converted=(||->Result<([Decimal;4],Decimal),String>{
          let mut rates=[Decimal::ZERO;4];let mut cross=Decimal::ONE;
          for (i,v) in [l_r,m_r,p_r,s_r].into_iter().enumerate(){let amount=v.checked_mul(mult).ok_or("project pricing overflow")?;let (priced,rate)=pricing::checked_convert(amount,src_cur,cur,effective_fx)?;rates[i]=priced;cross=rate;}
          Ok((rates,cross))
        })();
        let ([labor,mat,plant,sub],cross_rate)=match converted{Ok(r)=>r,Err(e)=>{pricing_issues.push(format!("{} / {}: FX unavailable: {}",q.entity_name,q.line_id,e));continue;}};
        let comp = (labor + mat + plant + sub)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        let line_total = (q.billable_quantity * comp)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

        // NRM3 30-year OPEX estimate = CAPEX * (annual_maint_pct / 100) * 30
        let opex_30 = (line_total * (opex_pct / dec!(100)) * Decimal::from(30))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

        direct_total += line_total;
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
            formula_audit: format!("{} | pricing basis: {} {} x original rate {} {} / {} x project factor {} x FX {} {}/{} (L/M/P/S separately rounded to cents); carbon estimate basis {}; price evidence: {}; factor evidence={}; FX reference={}; FX date={}",q.formula_audit,q.billable_quantity,q.unit, l_r+m_r+p_r+s_r,src_cur.code(),q.unit,mult,cross_rate,cur.code(),src_cur.code(),carbon_basis_description,external.and_then(|t|t.price.as_ref()).map(|p|format!("{} · {}",p.evidence,p.date)).unwrap_or_else(||prof.source_description().to_owned()),basis.factor_reference,basis.fx_reference,basis.fx_date),
            source_currency:Some(src_cur),source_composite_rate:Some(l_r+m_r+p_r+s_r),project_rate_factor:Some(mult),applied_cross_rate:Some(cross_rate),
        });
    }

    // Validate the entire fee graph, then evaluate it transactionally.
    // On an invalid graph the direct BOQ remains visible, but fee/tax
    // subtotals are not represented as a verified complete budget.
    if cur!=Currency::USD&&config.fee_items.iter().any(|f|f.enabled&&matches!(f.basis,FeeBasis::FixedAmount|FeeBasis::PerScheduleDay)){cross_currency_used=true;}
    if cross_currency_used&&!basis.fx_confirmed{pricing_issues.push("Unconfirmed FX estimate; confirm project currency basis".into());}
    let fee_result=if cross_currency_used&&fx_ok.is_err(){Err("invalid project FX basis".into())}else{fees::evaluate(config,direct_total,config.billing_days(qto),effective_fx)};
    let (fee_lines,non_tax_fees,tax_total)=match fee_result{
        Ok(r)=>(r.lines,r.non_tax_total,r.tax_total),
        Err(e)=>{pricing_issues.push(format!("Fee rules invalid: {e}"));(Vec::new(),Decimal::ZERO,Decimal::ZERO)}
    };

    let grand_excl = (direct_total + non_tax_fees)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let grand_incl =
        (grand_excl + tax_total).round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);

    // Legacy field names retained for serialization; deterministic fixed uplifts, NOT statistical quantiles.
    let risk_band = RiskConfidenceBand {
        p50_estimate: grand_incl,
        p80_estimate: (grand_incl * dec!(1.065))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        p90_estimate: (grand_incl * dec!(1.125))
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
    };

    let carbon_tco2e = if config.quantity_precision.is_some(){total_carbon_kg/dec!(1000)}else{(total_carbon_kg/dec!(1000)).round_dp_with_strategy(3,RoundingStrategy::MidpointAwayFromZero)};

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
        pricing_issues,pricing_basis:Some(basis),carbon_lines,carbon_issues,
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
    let mut out=String::from("\u{FEFF}LineID,PBS_Code,CBS_Code,Standard_Section,Entity,Description,Unit,Billable_Qty,Labor_Rate,Material_Rate,Plant_Rate,Subcontract_Rate,Composite_Rate,Line_Total,Carbon_kgCO2e,NRM3_30yr_OPEX,Audit_Formula,No,损耗率%,备品备件,标签,自定义,Source_Currency,Source_Composite_Rate,Price_Factor,Applied_FX\n");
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
        row.extend([l.source_currency.map(|v|v.code().to_owned()).unwrap_or_default(),l.source_composite_rate.map(|v|v.to_string()).unwrap_or_default(),l.project_rate_factor.map(|v|v.to_string()).unwrap_or_default(),l.applied_cross_rate.map(|v|v.to_string()).unwrap_or_default()]);
        out.push_str(&row.join(","));
        out.push('\n');
    }
    {
      let mut row=vec![String::new();26];row[0]=quote("SUMMARY");row[3]=quote(if report.pricing_issues.is_empty(){"DIRECT BOQ TOTAL"}else{"DIRECT BOQ SUBTOTAL - INCOMPLETE"});row[6]=quote(report.currency.code());row[13]=report.direct_cost_total.to_string();out.push_str(&row.join(","));out.push('\n');
    }
    for f in &report.fee_lines {
        let mut row=vec![String::new();26];
        row[0]=quote("FEE");row[1]=quote(&f.code);row[2]=quote(&f.category);row[3]=quote(&f.name);row[4]=quote(&f.category);row[5]=quote(&f.basis_label);row[6]=quote(report.currency.code());
        row[13]=f.amount.to_string();
        row[16]=quote(&format!("FeeID={}; configured value={}; charging basis={}; includes direct={}; dependencies={}; billing days={}",f.id,f.configured_value,f.base_amount.map(|v|v.to_string()).unwrap_or("N/A".into()),f.includes_direct,f.dependency_ids.join("|"),f.billing_days.map(|v|v.to_string()).unwrap_or("N/A".into())));
        out.push_str(&row.join(","));out.push('\n');
    }
    {
      let mut row=vec![String::new();26];row[0]=quote("GRAND_TOTAL");row[3]=quote(if report.pricing_issues.is_empty(){"TOTAL INCL TAX"}else{"PARTIAL TOTAL INCL TAX - INCOMPLETE"});row[6]=quote(report.currency.code());row[13]=report.grand_total_incl_tax.to_string();row[14]=report.total_embodied_carbon_tco2e.to_string();row[15]=report.total_nrm3_30yr_opex.to_string();
      row[16]=quote(&format!("Legacy internal estimate; not a verified NRM2 BQ. Fixed risk uplifts +6.5%={} / +12.5%={} (not statistical quantiles); 30-year maintenance is undiscounted direct cost x rate x30, not investment LCC; carbon {}",report.risk_band.p80_estimate,report.risk_band.p90_estimate,if report.carbon_issues.is_empty(){"known estimate"}else{"partial estimate - review required"}));out.push_str(&row.join(","));out.push('\n');
    }
    for c in &report.carbon_lines{if !report.boq_lines.iter().any(|l|l.line_id==c.line_id){let mut row=vec![String::new();26];row[0]=quote("CARBON_ONLY");row[4]=quote(&c.entity_name);row[6]=quote(&c.unit);row[14]=c.carbon_kgco2e.to_string();row[16]=quote(&format!("{} | original quantity with allowance={} {}, factor={} kgCO2e/{}, source={} (not priced)",c.line_id,c.original_quantity_with_allowance,c.unit,c.factor_kgco2e_per_unit,c.unit,c.source));out.push_str(&row.join(","));out.push('\n');}}
    for (kind,issues) in [("CARBON_REVIEW",&report.carbon_issues),("INCOMPLETE",&report.pricing_issues)]{for issue in issues{let mut row=vec![String::new();26];row[0]=quote(kind);row[16]=quote(issue);out.push_str(&row.join(","));out.push('\n');}}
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
        assert!(qto.geometry_issues.iter().any(|i|i.contains("复合配方尚未逐项确认")));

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
