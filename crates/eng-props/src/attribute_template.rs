//! Project-specific descriptive component metadata; never an NRM2 rule or physical material.
use super::*;
use std::collections::BTreeSet;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum Kind{#[default] Text,Decimal,Boolean}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Field{pub code:String,pub name:String,pub kind:Kind,pub unit:String,pub required:bool}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Template{pub id:String,pub version:u32,pub name:String,pub source:String,pub fields:Vec<Field>}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Assignment{pub template_id:String,pub version:u32,pub values:BTreeMap<String,String>}
impl Template{
 pub fn validate(&self)->Result<(),String>{
  if self.id.is_empty()||self.version!=1||self.name.trim().is_empty()||self.name.chars().count()>80||self.source.trim().is_empty()||self.source.chars().count()>500||self.fields.is_empty()||self.fields.len()>16{return Err("Template identity, source and 1–16 fields required / 模板来源及字段无效".into())}
  let mut codes=BTreeSet::new();
  for f in &self.fields{if f.code.is_empty()||f.code.len()>32||!f.code.chars().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||c=='_')||!codes.insert(&f.code)||f.name.trim().is_empty()||f.name.chars().count()>80||f.unit.chars().count()>24||(f.kind==Kind::Decimal&&f.unit.trim().is_empty())||(f.kind!=Kind::Decimal&&!f.unit.is_empty()){return Err("Field code/name/type/unit invalid or duplicated / 字段编号、名称、类型、单位无效或重复".into())}}
  Ok(())
 }
 pub fn assignment(&self,input:&BTreeMap<String,String>)->Result<Assignment,String>{
  self.validate()?;if input.keys().any(|k|!self.fields.iter().any(|f|&f.code==k)){return Err("Unknown field / 未知字段".into())}
  let mut values=BTreeMap::new();
  for f in &self.fields{
   let raw=input.get(&f.code).map(|s|s.trim()).unwrap_or("");
   if raw.is_empty(){if f.required{return Err(format!("Required / 必填: {}",f.name))}continue;}
   let value=match f.kind{
    Kind::Text=>{if raw.chars().count()>500||raw.chars().any(|c|c.is_control()){return Err(format!("Invalid text: {}",f.name))}raw.to_string()},
    Kind::Decimal=>{let v=Decimal::from_str_exact(raw).map_err(|_|format!("Invalid decimal: {}",f.name))?;if v.abs()>dec!(1000000000000){return Err("Decimal out of range".into())}v.normalize().to_string()},
    Kind::Boolean=>match raw{"true"|"false"=>raw.to_string(),_=>return Err(format!("Boolean must be true or false: {}",f.name))},
   };values.insert(f.code.clone(),value);
  }
  Ok(Assignment{template_id:self.id.clone(),version:self.version,values})
 }
 pub fn storage_key(&self)->String{format!("engos.attributes.{}.v{}",self.id,self.version)}
}

#[cfg(test)]
#[test]
fn template_types_and_required_values_are_exact(){
 let t=Template{id:"synthetic-template".into(),version:1,name:"Typed case".into(),source:"Synthetic source".into(),fields:vec![
  Field{code:"text".into(),name:"Description".into(),kind:Kind::Text,unit:String::new(),required:true},
  Field{code:"number".into(),name:"Quantity label".into(),kind:Kind::Decimal,unit:"m".into(),required:true},
  Field{code:"flag".into(),name:"Flag".into(),kind:Kind::Boolean,unit:String::new(),required:false},
 ]};
 let data=BTreeMap::from([("text".into(),"  test  ".into()),("number".into(),"0.000000000000000123".into()),("flag".into(),"false".into())]);
 let a=t.assignment(&data).unwrap();assert_eq!(a.values["number"],"0.000000000000000123");assert_eq!(a.values["text"],"test");assert_eq!(a.values["flag"],"false");
 let mut invalid=data.clone();invalid.insert("number".into(),"NaN".into());assert!(t.assignment(&invalid).is_err());invalid=data.clone();invalid.insert("flag".into(),"yes".into());assert!(t.assignment(&invalid).is_err());invalid=data.clone();invalid.remove("text");assert!(t.assignment(&invalid).is_err());invalid=data;invalid.insert("other".into(),"0".into());assert!(t.assignment(&invalid).is_err());
}
