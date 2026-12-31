//! Pinned, bounded source evidence for installed material A1-A3 only.
//! Official source: https://co2data.fi/api/co2data_construction.json
//! SYKE FI building construction release 1.01.012 (2026-12-15).
use super::*;
pub const KEY:&str="engos.source.carbon_binding_v1";
pub const DATA_URL:&str="https://co2data.fi/api/co2data_construction.json";
pub const DATA_SHA:&str="248f8e8bbe9888d25f3e4b7957ccf44ddbf6482033c2aa2ba3c5869af27c2466";
pub const DATA_VERSION:&str="1.01.012";
pub const DATA_DATE:&str="2026-12-15T10:08:58.960Z";
pub const METHOD_URL:&str="https://www.syke.fi/sites/default/files/documents/Environmental%20impact%20resource%20file%20specification%20for%20building%20construction.pdf";
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Record {
 pub key:&'static str,pub id:u64,pub uuid:&'static str,pub version:&'static str,pub updated:&'static str,
 pub name:&'static str,pub category:&'static str,pub unit:&'static str,pub typical:Decimal,pub conservative:Decimal,pub kg_per_unit:Decimal,pub report:&'static str,
}
impl Record{
 pub fn factor(&self)->Decimal{self.conservative*self.kg_per_unit}
 pub fn applicable(&self,category:&str,unit:&str,name:&str)->bool{
  let n=name.to_ascii_lowercase();
  category==self.category&&unit==self.unit&&if self.category=="Concrete"{
   n.contains("c35/45")&&!n.contains("reinforced")&&!n.contains("钢筋混凝土")&&!n.contains("air-entrained")&&!n.contains("air entrained")&&!n.contains("引气")
  }else{!n.contains("rebar")&&!n.contains("reinforcement")&&!n.contains("钢筋")}
 }
}
pub fn records()->[Record;2]{[
 Record{key:"FI-SYKE-1.01.012-7000000297",id:7000000297,uuid:"8f5b7d80-af37-4056-9fb3-4dbb8c5aa6b9",version:"1.01.008",updated:"2025-11-28T13:15:21.358Z",name:"Structural steel for load bearing structure",category:"StructuralSteel",unit:"kg",typical:dec!(2.5),conservative:dec!(3),kg_per_unit:Decimal::ONE,report:"https://co2data.fi/rakentaminen/reports/Steel%20R01.02.pdf"},
 Record{key:"FI-SYKE-1.01.012-7000001107",id:7000001107,uuid:"7766d509-b694-4eb4-9d76-f3c569739043",version:"1.01.007",updated:"2025-09-25T09:15:21.358Z",name:"Ready-mix concrete, C35/45",category:"Concrete",unit:"m3",typical:dec!(0.12),conservative:dec!(0.14),kg_per_unit:dec!(2400),report:"https://co2data.fi/rakentaminen/reports/Concrete%20R01.06.pdf"},
]}
pub fn get(key:&str)->Option<Record>{records().into_iter().find(|r|r.key==key)}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Binding {pub key:String,pub applicability:String,pub profile_name:String,pub category:String,pub unit:String,pub density:Decimal,pub composition:String}
pub fn binding(p:&PropertyProfile)->Option<Binding>{p.custom.get(KEY).and_then(|v|serde_json::from_str(v).ok())}
/// The binding is an explicit user applicability declaration, not product certification.
pub fn bind(p:&mut PropertyProfile,key:&str,reason:&str)->Result<(),String>{
 let r=get(key).ok_or("Unknown pinned carbon record")?;
 if !r.applicable(&p.category,&p.cost.unit,&p.name){return Err("Pinned carbon record category/declared unit mismatch".into())}
 if p.carbon.embodied_carbon_kgco2e_per_unit!=r.factor(){return Err("Carbon factor differs from pinned conservative A1-A3 source".into())}
 let reason=reason.trim();if reason.is_empty()||reason.chars().count()>500{return Err("Confirm Finnish applicability and material scope (1–500 chars)".into())}
 let b=Binding{key:key.into(),applicability:reason.into(),profile_name:p.name.clone(),category:p.category.clone(),unit:p.cost.unit.clone(),density:p.physical.density_kg_m3,composition:p.chemical.composition.clone()};
 p.custom.insert(KEY.into(),serde_json::to_string(&b).map_err(|e|e.to_string())?);Ok(())
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Evidence{
 pub publisher:String,pub region:String,pub dataset_version:String,pub dataset_date:String,pub dataset_sha256:String,pub dataset_url:String,pub specification_url:String,
 pub resource_id:u64,pub resource_uuid:String,pub resource_version:String,pub resource_updated:String,pub resource_name:String,pub report_url:String,
 pub module:String,pub native_unit:String,pub typical_kg_per_kg:Decimal,pub conservative_kg_per_kg:Decimal,pub kg_per_model_unit:Decimal,pub model_unit:String,pub applied_factor:Decimal,pub scope_confirmation:String,pub quantity_scope:String,
}
pub fn evidence(p:&PropertyProfile)->Option<Evidence>{
 let b=binding(p)?;let r=get(&b.key)?;
 if !r.applicable(&p.category,&p.cost.unit,&p.name)||p.carbon.embodied_carbon_kgco2e_per_unit!=r.factor()||b.profile_name!=p.name||b.category!=p.category||b.unit!=p.cost.unit||b.density!=p.physical.density_kg_m3||b.composition!=p.chemical.composition||b.applicability.trim().is_empty()||b.applicability.chars().count()>500{return None}
 Some(Evidence{publisher:"Syke, Finland".into(),region:"FI".into(),dataset_version:DATA_VERSION.into(),dataset_date:DATA_DATE.into(),dataset_sha256:DATA_SHA.into(),dataset_url:DATA_URL.into(),specification_url:METHOD_URL.into(),resource_id:r.id,resource_uuid:r.uuid.into(),resource_version:r.version.into(),resource_updated:r.updated.into(),resource_name:r.name.into(),report_url:r.report.into(),module:"A1-A3 Conservative".into(),native_unit:"kg CO2e/kg".into(),typical_kg_per_kg:r.typical,conservative_kg_per_kg:r.conservative,kg_per_model_unit:r.kg_per_unit,model_unit:r.unit.into(),applied_factor:r.factor(),scope_confirmation:b.applicability,quantity_scope:"Installed physical material only; excludes site waste A5, transport A4, use B, end of life C and benefits D. Ready-mix concrete excludes reinforcement. Generic Finnish data, not product EPD or building LCA.".into()})
}
#[cfg(test)]
#[test]
fn pinned_record_requires_actual_factor_and_scope(){
 let mut p=PropertyLibrary::default().get("mat-steel-s355").unwrap().clone();
 assert!(evidence(&p).is_none());
 p.custom.insert("engos.source.reference".into(),DATA_URL.into());assert!(evidence(&p).is_none());
 let r=records()[0].clone();assert_eq!(r.factor(),dec!(3));assert!(bind(&mut p,r.key,"Finnish steel").is_err());
 p.carbon.embodied_carbon_kgco2e_per_unit=r.factor();assert!(bind(&mut p,r.key,"").is_err());bind(&mut p,r.key,"Finnish generic load-bearing steel, installed material").unwrap();
 assert_eq!(evidence(&p).unwrap().resource_id,7000000297);
 p.carbon.embodied_carbon_kgco2e_per_unit=dec!(2.5);assert!(evidence(&p).is_none());
 let mut c=PropertyLibrary::default().get("mat-concrete-c35").unwrap().clone();let r=records()[1].clone();assert_eq!(r.factor(),dec!(336));assert!(!r.applicable(&c.category,&c.cost.unit,&c.name));c.name="Finnish ready-mix C35/45 concrete only".into();c.carbon.embodied_carbon_kgco2e_per_unit=r.factor();bind(&mut c,r.key,"Finnish ready-mix, concrete only, reinforcement measured separately").unwrap();assert_eq!(evidence(&c).unwrap().kg_per_model_unit,dec!(2400));c.cost.unit="kg".into();assert!(evidence(&c).is_none());
}
