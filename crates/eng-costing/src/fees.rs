//! Audited, deterministic fee calculation. All values are explicit project inputs,
//! not prescribed tax rates or verified legal/contractual rate schedules.
use super::*;
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone)]
pub struct FeeEvaluation{pub lines:Vec<EvaluatedFeeLine>,pub non_tax_total:Decimal,pub tax_total:Decimal}

/// Compile effective dependencies without mutating the user-ordered config.
/// Tax subtotal uses every enabled non-tax fee, regardless of insertion order.
/// Non-tax running subtotal retains the original configured non-tax order.
fn dependency_graph(config:&CostingConfig)->Result<(BTreeMap<String,usize>,Vec<Vec<usize>>,Vec<bool>),String>{
 if config.fee_items.len()>256{return Err("at most 256 fee rules are supported".into());}
 let mut by_id=BTreeMap::new();
 for (i,f) in config.fee_items.iter().enumerate(){
    if f.id.trim().is_empty()||f.code.trim().is_empty()||f.name.trim().is_empty()||f.category.trim().is_empty(){return Err("fee ID, code, name and category are required".into());}
    if by_id.insert(f.id.clone(),i).is_some(){return Err(format!("duplicate fee ID {}",f.id));}
 }
 let mut deps=vec![Vec::new();config.fee_items.len()];let mut direct=vec![false;config.fee_items.len()];
 for (i,f) in config.fee_items.iter().enumerate(){
  if !f.enabled{continue}
  match &f.basis{
   FeeBasis::PercentOfDirect|FeeBasis::PercentOfSubtotal|FeeBasis::PercentOfSelected{..}=>{
    if f.value<Decimal::ZERO||f.value>dec!(100)||f.value.normalize().scale()>6{return Err(format!("fee {} percentage must be 0–100 with up to 6 decimals",f.id));}
   }
   FeeBasis::FixedAmount|FeeBasis::PerScheduleDay=>{
    if f.value<Decimal::ZERO||f.value>dec!(1000000000000)||f.value.normalize().scale()>6{return Err(format!("fee {} amount must be 0–10^12 USD with up to 6 decimals",f.id));}
   }
  }
  match &f.basis{
   FeeBasis::PercentOfDirect=>direct[i]=true,
   FeeBasis::PercentOfSubtotal=>{
    direct[i]=true;deps[i]=config.fee_items.iter().enumerate().filter(|(j,g)|g.enabled&&g.category!="Tax"&&(f.category=="Tax"||*j<i)).map(|(j,_)|j).collect();
   }
   FeeBasis::PercentOfSelected{include_direct,fee_ids}=>{
    direct[i]=*include_direct;
    if !include_direct&&fee_ids.is_empty(){return Err(format!("fee {} has an empty selected basis",f.id));}
    let mut seen=BTreeSet::new();
    for dep in fee_ids{
      if !seen.insert(dep){return Err(format!("fee {} repeats selected dependency {}",f.id,dep));}
      let j=*by_id.get(dep).ok_or_else(||format!("fee {} references missing fee {}",f.id,dep))?;
      let g=&config.fee_items[j];
      if !g.enabled{return Err(format!("fee {} references disabled fee {}",f.id,dep));}
      if f.category!="Tax"&&g.category=="Tax"{return Err(format!("non-tax fee {} cannot depend on tax {}",f.id,dep));}
      deps[i].push(j);
    }
   }
   _=>{}
  }
 }
 Ok((by_id,deps,direct))
}
fn cents(d:Decimal)->Decimal{d.round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero)}
fn add(a:Decimal,b:Decimal)->Result<Decimal,String>{a.checked_add(b).ok_or("fee arithmetic overflow".into())}
fn fx_usd(v:Decimal,cur:Currency,fx:&FxRates)->Result<Decimal,String>{
 if cur==Currency::USD{return Ok(cents(v));}
 let from=*fx.per_usd.get(&Currency::USD).ok_or("missing USD exchange rate")?;
 let to=*fx.per_usd.get(&cur).ok_or("missing fee currency exchange rate")?;
 if from<=Decimal::ZERO||to<=Decimal::ZERO{return Err("nonpositive fee exchange rate".into());}
 Ok(cents(v.checked_div(from).and_then(|n|n.checked_mul(to)).ok_or("fee FX overflow")?))
}
fn visit(i:usize,config:&CostingConfig,deps:&[Vec<usize>],direct:&[bool],direct_amount:Decimal,days:i32,fx:&FxRates,marks:&mut [u8],out:&mut [Option<EvaluatedFeeLine>],order:&mut Vec<usize>)->Result<(),String>{
 if marks[i]==2{return Ok(())}if marks[i]==1{return Err(format!("fee dependency cycle at {}",config.fee_items[i].id))}
 marks[i]=1;
 for j in &deps[i]{visit(*j,config,deps,direct,direct_amount,days,fx,marks,out,order)?;}
 let f=&config.fee_items[i];let cur=config.display_currency;
 let mut base=if direct[i]{direct_amount}else{Decimal::ZERO};
 for j in &deps[i]{base=add(base,out[*j].as_ref().ok_or("fee dependency not evaluated")?.amount)?;}
 let ids=deps[i].iter().map(|j|config.fee_items[*j].id.clone()).collect::<Vec<_>>();
 let (amount,label,base_amount,billing_days)=match &f.basis{
  FeeBasis::PercentOfDirect|FeeBasis::PercentOfSubtotal|FeeBasis::PercentOfSelected{..}=>{
   let amount=cents(base.checked_mul(f.value).and_then(|v|v.checked_div(dec!(100))).ok_or("fee percentage overflow")?);
   let label=match &f.basis{
    FeeBasis::PercentOfDirect=>format!("{}% of Direct BOQ",f.value),
    FeeBasis::PercentOfSubtotal if f.category=="Tax"=>format!("{}% of Final Non-tax Subtotal",f.value),
    FeeBasis::PercentOfSubtotal=>format!("{}% of Running Non-tax Subtotal",f.value),
    _=>format!("{}% of Selected Fees (direct: {}; ids: {})",f.value,direct[i],ids.join(", ")),
   };
   (amount,label,Some(base),None)
  }
  FeeBasis::FixedAmount=>(fx_usd(f.value,cur,fx)?,"Fixed Provisional / Lump Sum".to_owned(),None,None),
  FeeBasis::PerScheduleDay=>{
   if !(0..=36500).contains(&days){return Err(format!("fee {} billing days outside 0–36500",f.id));}
   // Preserve original rounding convention: displayed daily rate rounded to cents.
   let rate=fx_usd(f.value,cur,fx)?;
   (cents(rate.checked_mul(Decimal::from(days)).ok_or("daily fee overflow")?),format!("{} {}/day x {} days",rate,cur.code(),days),Some(rate),Some(days))
  }
 };
 out[i]=Some(EvaluatedFeeLine{id:f.id.clone(),code:f.code.clone(),name:f.name.clone(),category:f.category.clone(),basis_label:label,amount,base_amount,dependency_ids:ids,includes_direct:direct[i],configured_value:f.value,billing_days});
 marks[i]=2;order.push(i);Ok(())
}
/// All-or-nothing evaluation. A bad graph never yields a deceptively partial fee total.
pub fn evaluate(config:&CostingConfig,direct_amount:Decimal,days:i32,fx:&FxRates)->Result<FeeEvaluation,String>{
 if direct_amount<Decimal::ZERO{return Err("negative direct BOQ subtotal".into());}
 let (_,deps,direct)=dependency_graph(config)?;let n=config.fee_items.len();let mut marks=vec![0;n];let mut resolved=vec![None;n];let mut order=vec![];
 // Visit the non-tax phase first, then tax; explicit dependency traversal is
 // deterministic and detects cycles across implicit subtotal edges as well.
 for tax in [false,true]{
  for (i,f) in config.fee_items.iter().enumerate(){
    if f.enabled&&(f.category=="Tax")==tax{visit(i,config,&deps,&direct,direct_amount,days,fx,&mut marks,&mut resolved,&mut order)?;}
  }
 }
 let mut non_tax_total=Decimal::ZERO;let mut tax_total=Decimal::ZERO;let mut lines=vec![];
 for i in order{
  let l=resolved[i].take().ok_or("fee evaluation missing result")?;
  if l.category=="Tax"{tax_total=add(tax_total,l.amount)?;}else{non_tax_total=add(non_tax_total,l.amount)?;}
  lines.push(l);
 }
 // Verify final aggregation can be represented before returning any result.
 add(add(direct_amount,non_tax_total)?,tax_total)?;
 Ok(FeeEvaluation{lines,non_tax_total,tax_total})
}

#[cfg(test)]
mod tests{
 use super::*;
 fn fee(id:&str,cat:&str,basis:FeeBasis,v:Decimal)->CostFeeItem{CostFeeItem{id:id.into(),code:id.into(),name:id.into(),category:cat.into(),basis,value:v,enabled:true}}
 fn conf()->CostingConfig{let mut c=CostingConfig::default();c.fee_items.clear();c}
 #[test]
 fn full_non_tax_subtotal_includes_new_fee_after_tax_insertion(){
  let mut c=conf();c.fee_items=vec![fee("fixed","Custom",FeeBasis::FixedAmount,dec!(20)),fee("days","Custom",FeeBasis::PerScheduleDay,dec!(10)),fee("pct","Custom",FeeBasis::PercentOfDirect,dec!(5)),fee("tax","Tax",FeeBasis::PercentOfSubtotal,dec!(10))];
  let f=FxRates::default();let a=evaluate(&c,dec!(100),10,&f).unwrap();assert_eq!(a.non_tax_total,dec!(125));assert_eq!(a.tax_total,dec!(22.50));
  c.fee_items.push(fee("late","Custom",FeeBasis::PercentOfDirect,dec!(10)));
  let b=evaluate(&c,dec!(100),10,&f).unwrap();let tax=b.lines.iter().find(|f|f.id=="tax").unwrap();assert_eq!(tax.base_amount,Some(dec!(235)));assert_eq!(tax.amount,dec!(23.50));assert!(tax.dependency_ids.contains(&"late".into()));assert_eq!(dec!(100)+b.non_tax_total+b.tax_total,dec!(258.50));
 }
 #[test]
 fn explicit_tax_basis_tax_on_tax_only_when_selected(){
  let mut c=conf();c.fee_items=vec![fee("other","Custom",FeeBasis::FixedAmount,dec!(20)),fee("included","Custom",FeeBasis::FixedAmount,dec!(5)),fee("taxA","Tax",FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["included".into()]},dec!(10)),fee("taxB","Tax",FeeBasis::PercentOfSelected{include_direct:false,fee_ids:vec!["taxA".into()]},dec!(5))];
  let r=evaluate(&c,dec!(100),10,&FxRates::default()).unwrap();assert_eq!(r.non_tax_total,dec!(25));assert_eq!(r.lines[2].base_amount,Some(dec!(105)));assert_eq!(r.lines[2].amount,dec!(10.50));assert_eq!(r.lines[3].amount,dec!(0.53));assert_eq!(r.tax_total,dec!(11.03));
 }
 #[test]
 fn rejects_graph_cycles_unknown_disabled_duplicate_self_and_invalid_values(){
  let mut c=conf();c.fee_items=vec![fee("a","Custom",FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["b".into()]},dec!(5)),fee("b","Custom",FeeBasis::PercentOfSubtotal,dec!(5))];
  let f=FxRates::default();assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("cycle"));
  c.fee_items[0].basis=FeeBasis::PercentOfSelected{include_direct:false,fee_ids:vec!["a".into()]};assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("cycle"));
  c.fee_items[0].basis=FeeBasis::PercentOfSelected{include_direct:false,fee_ids:vec!["missing".into()]};assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("missing"));
  c.fee_items[0].basis=FeeBasis::PercentOfDirect;c.fee_items[1].basis=FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["a".into(),"a".into()]};assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("repeats"));
  c.fee_items[1].basis=FeeBasis::PercentOfSelected{include_direct:true,fee_ids:vec!["a".into()]};c.fee_items[0].enabled=false;assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("disabled"));
  c.fee_items[0].enabled=true;c.fee_items[0].category="Tax".into();assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("cannot depend on tax"));
  c.fee_items[0].category="Custom".into();c.fee_items[1].id="a".into();assert!(evaluate(&c,dec!(100),1,&f).unwrap_err().contains("duplicate"));
  c.fee_items.truncate(1);c.fee_items[0].value=dec!(101);assert!(evaluate(&c,dec!(100),1,&f).is_err());c.fee_items[0].value=dec!(-1);assert!(evaluate(&c,dec!(100),1,&f).is_err());
  c.fee_items[0].value=dec!(10);c.fee_items[0].basis=FeeBasis::FixedAmount;c.display_currency=Currency::EUR;let mut f=FxRates::default();f.per_usd.remove(&Currency::EUR);assert!(evaluate(&c,dec!(100),1,&f).is_err());
 }
}
