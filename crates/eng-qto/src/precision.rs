//! Explicit project precision. Geometry and evidence remain exact within the
//! existing Decimal/numerical-layer bounds. Display rounding is not billing.
use super::*;
use std::collections::BTreeMap;

pub const UNITS:[&str;5]=["m3","m2","m","kg","nr"];
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct UnitPrecision{
    pub display_digits:u32,
    /// None means exact commercial allowance to the existing per-line currency
    /// rounding. Some means explicit per-line quantity rounding, not group billing.
    pub bill_digits:Option<u32>,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Policy{
    pub version:u32,pub id:Uuid,pub revision:u32,pub evidence:String,
    pub units:BTreeMap<String,UnitPrecision>,
}
impl Policy{
    pub fn validate(&self)->Result<(),String>{
        if self.version!=1||self.id.is_nil()||self.revision==0||self.evidence.trim().is_empty()||self.evidence.chars().count()>500{return Err("数量精度政策身份、版本或项目依据无效".into());}
        if self.units.len()!=UNITS.len()||UNITS.iter().any(|u|self.units.get(*u).is_none_or(|v|v.display_digits>9||v.bill_digits.is_some_and(|s|s>9)||(*u=="nr"&&(v.display_digits!=0||v.bill_digits.is_some_and(|s|s!=0))))){return Err("须完整设置五类单位0–9位精度；nr必须为整数".into());}
        Ok(())
    }
    pub fn display(&self,unit:&str,v:Decimal)->Decimal{
        self.units.get(unit).map_or(v,|u|round(v,u.display_digits))
    }
}
pub fn round(v:Decimal,digits:u32)->Decimal{v.round_dp_with_strategy(digits,RoundingStrategy::MidpointAwayFromZero)}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Row{
    pub policy_id:Uuid,pub policy_revision:u32,pub display_digits:u32,pub bill_digits:Option<u32>,
    pub exact_raw:Decimal,pub exact_allowance:Decimal,pub display_raw:Decimal,pub display_allowance:Decimal,
    pub charge_quantity:Decimal,pub price_reason:Option<String>,
}
pub fn row(policy:&Policy,unit:&str,raw:Decimal,allowance:Decimal)->Option<Row>{
    let u=policy.units.get(unit)?;let charge=u.bill_digits.map_or(allowance,|d|round(allowance,d));
    let reason=if unit=="nr"&&(raw.fract()!=Decimal::ZERO||allowance.fract()!=Decimal::ZERO){Some("nr非整数计费数量，须复核计量及损耗".into())}
        else if allowance>Decimal::ZERO&&charge==Decimal::ZERO{Some("正计量经所选计费精度舍入为零，未计价；请复核精度".into())}else{None};
    Some(Row{policy_id:policy.id,policy_revision:policy.revision,display_digits:u.display_digits,bill_digits:u.bill_digits,exact_raw:raw,exact_allowance:allowance,display_raw:round(raw,u.display_digits),display_allowance:round(allowance,u.display_digits),charge_quantity:charge,price_reason:reason})
}
impl Row{
    pub fn formula(&self)->String{
        format!(" | project quantity policy {} R{}; exact commercial raw {}; exact allowance {}; display {} ({} dp); charge {} ({}); HALF_AWAY_FROM_ZERO; display is not pricing",self.policy_id,self.policy_revision,self.exact_raw,self.exact_allowance,self.display_allowance,self.display_digits,self.charge_quantity,self.bill_digits.map(|d|format!("per-line {d} dp")).unwrap_or("exact allowance".into()))
    }
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Group{
    pub cbs:String,pub unit:String,pub property_id:String,pub rows:usize,
    pub exact_raw_total:Decimal,pub exact_allowance_total:Decimal,pub displayed_line_total:Decimal,
    pub display_group_total:Decimal,pub display_difference:Decimal,
    pub charge_total:Decimal,pub charge_difference:Decimal,pub price_blocked_rows:usize,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct Report{
    pub policy:Policy,pub groups:Vec<Group>,
    pub exact_known_concrete_m3:Decimal,pub exact_known_mass_kg:Decimal,pub exact_known_steel_kg:Decimal,
}
pub fn report(policy:&Policy,lines:&[QtoLineItem],concrete:Decimal,mass:Decimal,steel:Decimal)->Report{
    let mut groups=BTreeMap::new();
    for l in lines{
        let Some(t)=&l.precision else{continue};
        let key=(l.cbs_code.clone(),l.unit.clone(),l.property_id.clone());
        let g=groups.entry(key.clone()).or_insert(Group{cbs:key.0,unit:key.1,property_id:key.2,rows:0,exact_raw_total:Decimal::ZERO,exact_allowance_total:Decimal::ZERO,displayed_line_total:Decimal::ZERO,display_group_total:Decimal::ZERO,display_difference:Decimal::ZERO,charge_total:Decimal::ZERO,charge_difference:Decimal::ZERO,price_blocked_rows:0});
        g.rows+=1;g.exact_raw_total+=t.exact_raw;g.exact_allowance_total+=t.exact_allowance;g.displayed_line_total+=t.display_allowance;g.charge_total+=t.charge_quantity;g.price_blocked_rows+=usize::from(t.price_reason.is_some());
    }
    for g in groups.values_mut(){g.display_group_total=policy.display(&g.unit,g.exact_allowance_total);g.display_difference=g.displayed_line_total-g.display_group_total;g.charge_difference=g.charge_total-g.exact_allowance_total;}
    Report{policy:policy.clone(),groups:groups.into_values().collect(),exact_known_concrete_m3:concrete,exact_known_mass_kg:mass,exact_known_steel_kg:steel}
}
