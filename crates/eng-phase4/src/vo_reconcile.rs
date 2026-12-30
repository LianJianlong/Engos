//! Version comparison on stable quantity row identities and a common valuation currency.
//! Absent, excluded, and unpriced rows are distinct; all amounts are estimates.
use super::*;
use eng_costing::{CostSummaryReport,EvaluatedFeeLine,PricedBoqLine};
use eng_costing::pricing::PricingBasis;
use eng_qto::{QtoLineItem,QtoReport};
use std::collections::BTreeSet;

#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct VoLineSide{
 pub status:String,pub measured_quantity:Option<Decimal>,pub commercial_quantity:Option<Decimal>,
 pub unit_rate:Option<Decimal>,pub amount:Option<Decimal>,pub property_id:Option<String>,pub basis_sha256:Option<String>,
 pub source_currency:Option<String>,pub source_rate:Option<Decimal>,pub applied_fx:Option<Decimal>,pub pricing_factor:Option<Decimal>,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct VoLineReconciliation{
 pub entity_id:Uuid,pub line_id:String,pub cbs_code:String,pub unit:String,pub entity_name:String,
 pub baseline:VoLineSide,pub current:VoLineSide,pub quantity_delta:Option<Decimal>,pub amount_delta:Option<Decimal>,
 pub quantity_effect:Option<Decimal>,pub rate_effect:Option<Decimal>,pub rounding_residual:Option<Decimal>,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct VoFeeReconciliation{
 pub id:String,pub tax:bool,pub baseline:Option<EvaluatedFeeLine>,pub current:Option<EvaluatedFeeLine>,pub amount_delta:Option<Decimal>,
}
#[derive(Debug,Clone,Default,Serialize,Deserialize)]
pub struct VoReconciliation{
 pub pricing_complete:bool,pub carbon_complete:bool,pub baseline_direct:Decimal,pub current_direct:Decimal,
 pub baseline_fees:Decimal,pub current_fees:Decimal,pub baseline_tax:Decimal,pub current_tax:Decimal,
 pub known_row_delta:Decimal,pub known_fee_delta:Decimal,pub known_tax_delta:Decimal,pub total_delta_residual:Option<Decimal>,
 pub comparison_fx:Option<PricingBasis>,pub baseline_original_basis:Option<PricingBasis>,
 pub lines:Vec<VoLineReconciliation>,pub fees:Vec<VoFeeReconciliation>,pub issues:Vec<String>,pub pricing_reconciliation_issues:Vec<String>,
}
type Key=(Uuid,String,String,String);
fn qkey(q:&QtoLineItem)->Key{(q.entity_id,q.line_id.clone(),q.cbs_code.clone(),q.unit.clone())}
fn pkey(q:&PricedBoqLine)->Key{(q.entity_id,q.line_id.clone(),q.cbs_code.clone(),q.unit.clone())}
fn side(q:Option<&&QtoLineItem>,p:Option<&&PricedBoqLine>,can_absent:bool)->VoLineSide{
 let absent=q.is_none()&&p.is_none()&&can_absent;
 VoLineSide{status:if absent{"ABSENT"}else if q.is_none(){"UNKNOWN_QUANTITY"}else if p.is_none(){"UNPRICED"}else{"PRICED_ESTIMATE"}.into(),
 measured_quantity:q.and_then(|q|q.model_quantity).or(absent.then_some(Decimal::ZERO)),
 commercial_quantity:q.map(|q|q.billable_quantity).or(absent.then_some(Decimal::ZERO)),
 unit_rate:p.map(|p|p.composite_unit_rate),amount:p.map(|p|p.line_total).or(absent.then_some(Decimal::ZERO)),
 property_id:q.map(|q|q.property_id.clone()),basis_sha256:q.map(|q|q.basis_sha256.clone()),
 source_currency:p.and_then(|p|p.source_currency.map(|c|c.code().to_owned())),source_rate:p.and_then(|p|p.source_composite_rate),
 applied_fx:p.and_then(|p|p.applied_cross_rate),pricing_factor:p.and_then(|p|p.project_rate_factor)}
}
fn valid_q(q:&QtoReport)->bool{q.unclassified_draft_ids.is_empty()&&q.geometry_issues.is_empty()&&q.material_issues.is_empty()}
pub(super) fn reconcile(base_e:&[EngineeringEntity],rev_e:&[EngineeringEntity],bq:&QtoReport,rq:&QtoReport,bc:&CostSummaryReport,rc:&CostSummaryReport,original:&CostingConfig)->VoReconciliation{
 let mut issues=Vec::new();
 for (label,q,es) in [("Baseline",bq,base_e),("Current",rq,rev_e)]{
  if !q.unclassified_draft_ids.is_empty(){issues.push(format!("{label}: {} uncoded entities; excluded from valuation",q.unclassified_draft_ids.len()));}
  if es.iter().map(|e|e.id).collect::<BTreeSet<_>>().len()!=es.len(){issues.push(format!("{label}: duplicate entity ID"));}
  if q.lines.iter().map(qkey).collect::<BTreeSet<_>>().len()!=q.lines.len(){issues.push(format!("{label}: duplicate quantity row identity"));}
 }
 let bqm=bq.lines.iter().map(|l|(qkey(l),l)).collect::<BTreeMap<_,_>>();
 let rqm=rq.lines.iter().map(|l|(qkey(l),l)).collect::<BTreeMap<_,_>>();
 let bpm=bc.boq_lines.iter().map(|l|(pkey(l),l)).collect::<BTreeMap<_,_>>();
 let rpm=rc.boq_lines.iter().map(|l|(pkey(l),l)).collect::<BTreeMap<_,_>>();
 let be=base_e.iter().map(|e|e.id).collect::<BTreeSet<_>>();let re=rev_e.iter().map(|e|e.id).collect::<BTreeSet<_>>();
 let mut keys=BTreeSet::new();for k in bqm.keys().chain(rqm.keys()).chain(bpm.keys()).chain(rpm.keys()){keys.insert(k.clone());}
 let mut lines=Vec::new();
 for key in keys{
  let b=side(bqm.get(&key),bpm.get(&key),!be.contains(&key.0)||valid_q(bq));
  let r=side(rqm.get(&key),rpm.get(&key),!re.contains(&key.0)||valid_q(rq));
  let quantity_delta=b.commercial_quantity.zip(r.commercial_quantity).map(|(b,r)|r-b);
  let amount_delta=b.amount.zip(r.amount).map(|(b,r)|r-b);
  let name=rqm.get(&key).or_else(||bqm.get(&key)).map(|l|l.entity_name.clone()).or_else(||rpm.get(&key).or_else(||bpm.get(&key)).map(|l|l.entity_name.clone())).unwrap_or_default();
  let effect=if let (Some(bq),Some(rq),Some(br),Some(rr),Some(delta))=(b.commercial_quantity,r.commercial_quantity,b.unit_rate,r.unit_rate,amount_delta){
   let q=(rq-bq)*br;let p=rq*(rr-br);(Some(q),Some(p),Some(delta-q-p))
  }else{(None,None,None)};
  lines.push(VoLineReconciliation{entity_id:key.0,line_id:key.1,cbs_code:key.2,unit:key.3,entity_name:name,baseline:b,current:r,quantity_delta,amount_delta,quantity_effect:effect.0,rate_effect:effect.1,rounding_residual:effect.2});
 }
 // Tax classification is part of the key because reclassifying a fee from non-tax
 // to tax is removal in one subtotal and addition in the other, not zero change.
 let bf=bc.fee_lines.iter().map(|l|((l.id.clone(),l.category=="Tax"),l)).collect::<BTreeMap<_,_>>();
 let rf=rc.fee_lines.iter().map(|l|((l.id.clone(),l.category=="Tax"),l)).collect::<BTreeMap<_,_>>();
 let fk=bf.keys().chain(rf.keys()).cloned().collect::<BTreeSet<_>>();let mut fees=Vec::new();
 for (id,tax) in fk{
  let key=(id.clone(),tax);let b=bf.get(&key).map(|l|(*l).clone());let r=rf.get(&key).map(|l|(*l).clone());
  let bv=b.as_ref().map(|l|l.amount).or_else(||bc.pricing_issues.is_empty().then_some(Decimal::ZERO));
  let rv=r.as_ref().map(|l|l.amount).or_else(||rc.pricing_issues.is_empty().then_some(Decimal::ZERO));
  fees.push(VoFeeReconciliation{id,tax,baseline:b,current:r,amount_delta:bv.zip(rv).map(|(b,r)|r-b)});
 }
 let known_row_delta=lines.iter().filter_map(|l|l.amount_delta).sum();
 let known_fee_delta=fees.iter().filter(|l|!l.tax).filter_map(|l|l.amount_delta).sum();
 let known_tax_delta=fees.iter().filter(|l|l.tax).filter_map(|l|l.amount_delta).sum();
 let mut pricing_reconciliation_issues=Vec::new();
 if lines.iter().any(|l|l.amount_delta.is_none()){pricing_reconciliation_issues.push("One or more VO row differences are unknown".into());}
 if fees.iter().any(|l|l.amount_delta.is_none()){pricing_reconciliation_issues.push("One or more VO fee differences are unknown".into());}
 let mut pricing_complete=issues.is_empty()&&bc.pricing_issues.is_empty()&&rc.pricing_issues.is_empty()&&lines.iter().all(|l|l.amount_delta.is_some())&&fees.iter().all(|f|f.amount_delta.is_some());
 let residual=pricing_complete.then_some(rc.grand_total_incl_tax-bc.grand_total_incl_tax-known_row_delta-known_fee_delta-known_tax_delta);
 if residual.is_some_and(|v|v!=Decimal::ZERO){pricing_reconciliation_issues.push("VO reconciliation does not equal total delta".into());pricing_complete=false;}
 let carbon_complete=issues.is_empty()&&bc.carbon_issues.is_empty()&&rc.carbon_issues.is_empty();
 VoReconciliation{pricing_complete,carbon_complete,baseline_direct:bc.direct_cost_total,current_direct:rc.direct_cost_total,baseline_fees:bc.indirect_and_fees_total,current_fees:rc.indirect_and_fees_total,baseline_tax:bc.tax_total,current_tax:rc.tax_total,known_row_delta,known_fee_delta,known_tax_delta,total_delta_residual:residual,comparison_fx:rc.pricing_basis.clone(),baseline_original_basis:Some(original.effective_pricing_basis()),lines,fees,issues,pricing_reconciliation_issues}
}
