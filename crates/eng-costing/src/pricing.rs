//! Project-specific rate and currency valuation basis. No implicit market
//! index or FX fallback is accepted as verified project pricing.
use super::*;

#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct PricingBasis{
 pub factor:Decimal,
 #[serde(default)] pub factor_reference:String,
 #[serde(default)] pub factor_confirmed:bool,
 #[serde(default)] pub fx_rates:Option<FxRates>,
 #[serde(default)] pub fx_reference:String,
 #[serde(default)] pub fx_date:String,
 #[serde(default)] pub fx_confirmed:bool,
}
impl Default for PricingBasis{
 fn default()->Self{Self{factor:Decimal::ONE,factor_reference:String::new(),factor_confirmed:false,fx_rates:None,fx_reference:String::new(),fx_date:String::new(),fx_confirmed:false}}
}
impl PricingBasis{
 pub fn legacy(factor:Decimal)->Self{Self{factor,factor_reference:if factor==Decimal::ONE{"Neutral original rates".into()}else{"Unconfirmed legacy standard multiplier".into()},..Default::default()}}
 pub fn validate_factor(&self)->Result<(),String>{
  if self.factor<=Decimal::ZERO||self.factor>dec!(10)||self.factor.normalize().scale()>6{return Err("project price factor must be >0 and <=10 with up to 6 decimals".into());}
  if self.factor!=Decimal::ONE&&self.factor_confirmed&&(self.factor_reference.trim().is_empty()||self.factor_reference.chars().count()>500){return Err("confirmed price factor requires 1–500 characters of evidence".into());}
  Ok(())
 }
 pub fn validate_fx(&self)->Result<(),String>{
  if let Some(rates)=&self.fx_rates{
    if rates.per_usd.get(&Currency::USD)!=Some(&Decimal::ONE){return Err("USD base exchange rate must equal 1".into());}
    for (cur,v) in &rates.per_usd{if !(dec!(0.000001)..=dec!(1000000)).contains(v)||v.normalize().scale()>12{return Err(format!("invalid exchange rate {}",cur.code()));}}
  }
  if self.fx_confirmed{
   if self.fx_rates.is_none()||self.fx_reference.trim().is_empty()||self.fx_reference.chars().count()>500{return Err("confirmed exchange rates require a project table and 1–500 characters of evidence".into());}
   if self.fx_date.len()!=10||chrono::NaiveDate::parse_from_str(&self.fx_date,"%Y-%m-%d").is_err(){return Err("confirmed exchange rates require a valid YYYY-MM-DD basis date".into());}
  }
  Ok(())
 }
 pub fn validate(&self)->Result<(),String>{self.validate_factor()?;self.validate_fx()}
}
impl CostingConfig{
 /// Existing ECPs preserve their prior multiplier as an explicitly
 /// unconfirmed legacy basis. New configs start at factor 1.
 pub fn effective_pricing_basis(&self)->PricingBasis{self.pricing_basis.clone().unwrap_or_else(||PricingBasis::legacy(resolve_plugin(&self.standard_pack_id).regional_rate_multiplier()))}
 /// Normalize cost comparison to the current FX table without overwriting
 /// historical project factor or fee configuration.
 pub fn normalize_fx_to(&mut self,other:&Self){
  let mut historical=self.effective_pricing_basis();let current=other.effective_pricing_basis();
  historical.fx_rates=current.fx_rates;historical.fx_reference=current.fx_reference;historical.fx_date=current.fx_date;historical.fx_confirmed=current.fx_confirmed;
  self.pricing_basis=Some(historical);
 }
}
/// Decimal FX conversion, never treats an unavailable or nonpositive rate
/// as 1. Returns both rounded converted value and actual cross-rate.
pub fn checked_convert(value:Decimal,from:Currency,to:Currency,fx:&FxRates)->Result<(Decimal,Decimal),String>{
 if from==to{return Ok((value.round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero),Decimal::ONE));}
 if fx.per_usd.get(&Currency::USD)!=Some(&Decimal::ONE){return Err("USD base exchange rate must equal 1".into());}
 let source=*fx.per_usd.get(&from).ok_or_else(||format!("missing exchange rate {}",from.code()))?;
 let target=*fx.per_usd.get(&to).ok_or_else(||format!("missing exchange rate {}",to.code()))?;
 for (cur,v) in [(from,source),(to,target)]{if !(dec!(0.000001)..=dec!(1000000)).contains(&v)||v.normalize().scale()>12{return Err(format!("invalid exchange rate {}",cur.code()));}}
 let rate=target.checked_div(source).ok_or("exchange rate arithmetic overflow")?;
 let val=value.checked_mul(target).and_then(|v|v.checked_div(source)).ok_or("exchange amount arithmetic overflow")?;
 Ok((val.round_dp_with_strategy(2,RoundingStrategy::MidpointAwayFromZero),rate))
}

#[test]
fn checked_fx_and_legacy_factor_are_explicit(){
 let mut fx=FxRates::default();fx.per_usd.insert(Currency::EUR,dec!(0.8));
 assert_eq!(checked_convert(dec!(120),Currency::EUR,Currency::USD,&fx).unwrap(),(dec!(150),dec!(1.25)));
 assert_eq!(checked_convert(dec!(20),Currency::USD,Currency::EUR,&fx).unwrap(),(dec!(16),dec!(0.8)));
 fx.per_usd.remove(&Currency::EUR);assert!(checked_convert(dec!(100),Currency::EUR,Currency::USD,&fx).is_err());
 fx.per_usd.insert(Currency::EUR,Decimal::ZERO);assert!(checked_convert(dec!(100),Currency::EUR,Currency::USD,&fx).is_err());assert!(checked_convert(dec!(100),Currency::USD,Currency::EUR,&fx).is_err());
 assert_eq!(checked_convert(dec!(100),Currency::USD,Currency::USD,&fx).unwrap().0,dec!(100));
 let mut c=CostingConfig::for_standard("cn-gb50500",Currency::USD,10);assert_eq!(c.effective_pricing_basis().factor,Decimal::ONE);
 c.pricing_basis=None;assert_eq!(c.effective_pricing_basis().factor,dec!(0.78));assert!(!c.effective_pricing_basis().factor_confirmed);
 c.switch_standard("us-csi-masterformat");assert_eq!(c.effective_pricing_basis().factor,dec!(0.78));
 let mut b=PricingBasis::default();b.factor=dec!(1.2);b.factor_confirmed=true;assert!(b.validate().is_err());b.factor_reference="synthetic factor basis".into();assert!(b.validate().is_ok());
 b.fx_confirmed=true;b.fx_rates=Some(FxRates::default());b.fx_reference="synthetic FX basis".into();b.fx_date="2026-02-31".into();assert!(b.validate().is_err());b.fx_date="2026-12-29".into();assert!(b.validate().is_ok());
}
