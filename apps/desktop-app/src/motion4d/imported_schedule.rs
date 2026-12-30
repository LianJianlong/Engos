//! Strict read-only import of P6 XER planned dates and Microsoft Project XML scheduled dates.
//! Official field references:
//! https://docs.oracle.com/cd/G48897_01/English/Mapping_and_Schema/xer_import_export_data_map_project/97906.htm
//! https://learn.microsoft.com/en-us/office-project/xml-data-interchange/task-element?view=project-client-2016
use chrono::{NaiveDateTime,DateTime,Utc};
use eng_bim::{ImportedMotionPlan,ImportedMotionTask};
use std::collections::{BTreeMap,BTreeSet};
use uuid::Uuid;
use xml::reader::{EventReader,XmlEvent};

pub const SIZE_LIMIT:usize=16*1024*1024;
pub const MAX_TASKS:usize=4096;

pub fn clock(s:&str)->Result<i64,String>{
    // Deliberately refuse offsets/zone suffixes; source local civil clocks
    // are replayed unchanged, not reinterpreted in a default time zone.
    let s=s.trim();
    for format in ["%Y-%m-%dT%H:%M:%S","%Y-%m-%d %H:%M:%S","%Y-%m-%dT%H:%M","%Y-%m-%d %H:%M"]{
        if let Ok(date)=NaiveDateTime::parse_from_str(s,format){
            let t=date.and_utc().timestamp();if (-2208988800..=7258118400).contains(&t){return Ok(t)}
        }
    }
    Err(format!("日期时间缺失/不支持：{s}；需明确本地 YYYY-MM-DD HH:MM[:SS]，不推断时区"))
}
pub fn clock_label(t:i64)->String{DateTime::<Utc>::from_timestamp(t,0).map(|d|d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or("无效时点".into())}
fn checked_task(key:String,code:String,name:String,wbs:String,start:&str,finish:&str)->Result<ImportedMotionTask,String>{
    if key.trim().is_empty()||code.trim().is_empty()||name.trim().is_empty()||key.len()>256||code.len()>256||name.len()>1024||wbs.len()>2048{return Err("活动唯一ID、编号、名称缺失或超界".into())}
    let a=clock(start).map_err(|e|format!("{code}: {e}"))?;let b=clock(finish).map_err(|e|format!("{code}: {e}"))?;
    if b<a{return Err(format!("{code}: 完工早于开工"))}
    Ok(ImportedMotionTask{key,code,name,wbs,start_second:a,finish_second:b})
}
fn validate(rows:&[ImportedMotionTask])->Result<(),String>{
    if rows.is_empty()||rows.len()>MAX_TASKS{return Err("须含1–4096项有效明细活动".into())}
    let mut ids=BTreeSet::new();for t in rows{if !ids.insert(&t.key){return Err(format!("重复活动唯一ID：{}",t.key))}}
    let start=rows.iter().map(|t|t.start_second).min().unwrap();let finish=rows.iter().map(|t|t.finish_second).max().unwrap();
    if finish-start>36500*86400{return Err("外部计划时间跨度超过100年".into())}Ok(())
}
fn xml_import(s:&str)->Result<(String,Vec<ImportedMotionTask>,u32),String>{
    if s.contains("<!DOCTYPE")||s.contains("<!ENTITY"){return Err("拒绝带DTD/实体声明的XML".into())}
    let mut stack=Vec::<String>::new();let mut project=BTreeMap::<String,String>::new();
    let mut task:Option<BTreeMap<String,String>>=None;let mut rows=vec![];let mut ignored=0u32;let mut seen=BTreeSet::new();
    for ev in EventReader::from_str(s){
        match ev.map_err(|e|format!("XML解析错误：{e}"))?{
            XmlEvent::StartElement{name,..}=>{
                if stack.len()>64{return Err("XML嵌套过深".into())}
                let local=name.local_name;
                if stack.is_empty()&&(local!="Project"||name.namespace.as_deref()!=Some("http://schemas.microsoft.com/project")){return Err("不是受支持的Microsoft Project XML命名空间".into())}
                if (stack.len()==1&&local=="Tasks"||stack.len()==2&&stack[1]=="Tasks"&&local=="Task"||stack.len()==3&&stack[1]=="Tasks"&&stack[2]=="Task"&&["UID","ID","Name","WBS","OutlineNumber","Start","Finish","Summary","ExternalTask"].contains(&local.as_str()))&&name.namespace.as_deref()!=Some("http://schemas.microsoft.com/project"){return Err("Project Task字段命名空间异常".into())}
                if stack.len()==3&&stack[1]=="Tasks"&&stack[2]=="Task"&&["UID","ID","Name","WBS","OutlineNumber","Start","Finish","Summary","ExternalTask"].contains(&local.as_str()){
                    if let Some(row)=&mut task{if row.insert(local.clone(),String::new()).is_some(){return Err(format!("Task字段重复：{local}"))}}
                }
                stack.push(local.clone());
                if stack.len()==3&&stack[0]=="Project"&&stack[1]=="Tasks"&&local=="Task"{task=Some(BTreeMap::new());}
            }
            XmlEvent::Characters(s)|XmlEvent::CData(s)=>{
                if stack.len()==4&&stack[0]=="Project"&&stack[1]=="Tasks"&&stack[2]=="Task"{if let Some(row)=&mut task{let field=&stack[3];if ["UID","ID","Name","WBS","OutlineNumber","Start","Finish","Summary","ExternalTask"].contains(&field.as_str()){row.entry(field.clone()).or_default().push_str(&s);}}}
                else if stack.len()==2&&["UID","Name","Title"].contains(&stack[1].as_str()){project.entry(stack[1].clone()).or_default().push_str(&s);}
            }
            XmlEvent::EndElement{..}=>{
                if stack.len()==3&&stack[0]=="Project"&&stack[1]=="Tasks"&&stack[2]=="Task"{
                    let r=task.take().ok_or("Task不完整")?;let get=|k:&str|r.get(k).map(|s|s.trim()).unwrap_or("");
                    let uid=get("UID");if uid.is_empty()||!seen.insert(uid.to_owned()){return Err(format!("Project Task UID缺失或重复：{uid}"))}
                    if get("Summary")=="1"||get("Summary")=="true"||uid=="0"{ignored+=1;}
                    else{
                        if matches!(get("ExternalTask"),"1"|"true"){return Err(format!("外部链接任务UID {uid} 未导入完整外部计划"))}
                        let code=if get("ID").is_empty(){uid}else{get("ID")};let wbs=if get("WBS").is_empty(){get("OutlineNumber")}else{get("WBS")};
                        rows.push(checked_task(uid.into(),code.into(),get("Name").into(),wbs.into(),get("Start"),get("Finish"))?);
                    }
                }
                stack.pop().ok_or("XML层级不完整")?;
            } _=>{}
        }
    }
    let project_key=project.get("UID").filter(|s|!s.trim().is_empty()).or_else(||project.get("Name")).or_else(||project.get("Title")).cloned().unwrap_or_else(||"Project XML（无源项目UID）".into());
    Ok((project_key,rows,ignored))
}
fn parse_xer(s:&str)->Result<(String,Vec<ImportedMotionTask>,u32),String>{
    let mut table=String::new();let mut fields=Vec::<String>::new();let mut tasks=Vec::<BTreeMap<String,String>>::new();let mut wbs=BTreeMap::new();let mut projects=BTreeSet::new();let mut header=false;let mut end=false;
    for line in s.lines(){
        let p:Vec<_>=line.trim_end_matches('\r').split('\t').collect();match p.first().copied(){
            Some("ERMHDR")=>header=true,
            Some("%T")=>{table=p.get(1).copied().unwrap_or("").into();fields.clear();}
            Some("%F")=>{fields=p[1..].iter().map(|s|s.to_string()).collect();let n=fields.iter().collect::<BTreeSet<_>>().len();if n!=fields.len(){return Err("XER字段头重复".into())}}
            Some("%R") if matches!(table.as_str(),"TASK"|"PROJWBS"|"PROJECT")=>{
                if fields.is_empty()||p.len()-1!=fields.len(){return Err(format!("XER {table} 字段数量不匹配"))}
                let row:BTreeMap<String,String>=fields.iter().cloned().zip(p[1..].iter().map(|s|s.to_string())).collect();
                let get=|k:&str|row.get(k).map(String::as_str).unwrap_or("");
                match table.as_str(){
                    "TASK"=>{if tasks.len()>=MAX_TASKS{return Err("XER明细超过4096项".into())}tasks.push(row);}
                    "PROJECT"=>{if get("proj_id").is_empty()||!projects.insert(get("proj_id").to_owned()){return Err("XER项目ID缺失或重复".into())}}
                    _=>{let key=get("wbs_id");if key.is_empty()||wbs.insert(key.to_owned(),format!("{} {}",get("wbs_short_name"),get("wbs_name"))).is_some(){return Err("XER WBS ID缺失或重复".into())}}
                }
            }
            Some("%E")=>end=true,
            _=>{}
        }
    }
    if !header||!end||projects.len()!=1{return Err("须为完整单项目 XER（ERMHDR、PROJECT、%E）".into())}
    let project=projects.into_iter().next().unwrap();
    let mut rows=vec![];let mut ignored=0;let mut seen=BTreeSet::new();
    for row in tasks{
        let get=|k:&str|row.get(k).map(String::as_str).unwrap_or("");
        if get("proj_id")!=project{return Err("XER含跨项目活动；请导出单项目".into())}
        if get("task_id").is_empty()||!seen.insert(get("task_id").to_owned()){return Err("XER 活动唯一ID缺失或重复".into())}
        // P6 WBS-summary records are not detail construction activities.
        if get("task_type")=="TT_WBS"{ignored+=1;continue}
        let key=get("task_id");let w=get("wbs_id");let label=if w.is_empty(){String::new()}else{wbs.get(w).cloned().unwrap_or_else(||format!("WBS ID {w}"))};
        rows.push(checked_task(key.into(),get("task_code").into(),get("task_name").into(),label,get("target_start_date"),get("target_end_date"))?);
    }
    Ok((project,rows,ignored))
}
pub fn import(name:&str,bytes:&[u8])->Result<ImportedMotionPlan,String>{
    if bytes.is_empty()||bytes.len()>SIZE_LIMIT{return Err("计划文件为空或超过16MiB".into())}
    let s=std::str::from_utf8(bytes).map_err(|_|"当前支持UTF-8 XER/XML；请在源系统导出UTF-8或转换副本，不接受乱码")?.trim_start_matches('\u{feff}');
    let lower=name.to_ascii_lowercase();
    let (format,basis,(project_key,tasks,ignored_summary_count))=if lower.ends_with(".xer"){("P6-XER","P6 TASK.target_start_date / target_end_date (planned dates)",parse_xer(s)?)}else if lower.ends_with(".xml"){("MS-Project-XML","Microsoft Project Task.Start / Finish (scheduled dates)",xml_import(s)?)}else{return Err("只支持 P6 .xer、Microsoft Project .xml 导出文件；不读取 .mpp 专有二进制".into())};
    validate(&tasks)?;
    Ok(ImportedMotionPlan{id:Uuid::new_v4(),format:format.into(),project_key,source_name:name.into(),source_sha256:eng_bundle::sha256_bytes(bytes),date_basis:basis.into(),tasks,ignored_summary_count})
}

#[cfg(test)]
pub(super) mod tests{
    use super::*;
    pub(crate) const XML:&str=r#"<?xml version="1.0" encoding="UTF-8"?>
<Project xmlns="http://schemas.microsoft.com/project"><UID>test</UID><Tasks>
<Task><UID>0</UID><ID>0</ID><Name>Project</Name><Summary>1</Summary></Task>
<Task><UID>101</UID><ID>1</ID><Name>移动模块</Name><WBS>1.1</WBS><Start>2027-01-04T08:00:00</Start><Finish>2027-01-04T12:00:00</Finish><Summary>0</Summary></Task>
<Task><UID>102</UID><ID>2</ID><Name>安装设备</Name><WBS>1.2</WBS><Start>2027-01-04T12:00:00</Start><Finish>2027-01-04T13:00:00</Finish></Task>
</Tasks></Project>"#;
    pub(crate) fn xer()->String{[
        "ERMHDR\t26.0",
        "%T\tPROJECT","%F\tproj_id","%R\t100",
        "%T\tPROJWBS","%F\twbs_id\twbs_short_name\twbs_name","%R\t200\tW1\t施工测试",
        "%T\tTASK","%F\tproj_id\ttask_id\ttask_code\ttask_name\twbs_id\ttask_type\ttarget_start_date\ttarget_end_date",
        "%R\t100\t101\tA101\t移动模块\t200\tTT_Task\t2027-01-04 08:00\t2027-01-04 12:00",
        "%R\t100\t102\tA102\t安装设备\t200\tTT_Task\t2027-01-04 12:00\t2027-01-04 13:00","%E"].join("\n")}
    #[test]fn both_formats_preserve_source_dates_and_reject_bad_inputs(){
        let x=import("p6.xer",xer().as_bytes()).unwrap();let m=import("project.xml",XML.as_bytes()).unwrap();
        assert_eq!(x.tasks.len(),2);assert_eq!(m.ignored_summary_count,1);
        assert_eq!(x.tasks[0].start_second,m.tasks[0].start_second);assert_eq!(x.tasks[0].finish_second,m.tasks[0].finish_second);
        assert_eq!(x.tasks[0].key,"101");assert_eq!(x.tasks[0].code,"A101");assert!(x.tasks[0].wbs.contains("W1"));assert_eq!(m.tasks[0].wbs,"1.1");
        assert!(import("x.mpp",XML.as_bytes()).is_err());
        assert!(import("x.xml",XML.replace("<UID>102</UID>","<UID>101</UID>").as_bytes()).is_err());
        assert!(import("x.xml",XML.replace("2027-01-04T08:00:00","2027-01-04T08:00:00Z").as_bytes()).is_err());
        assert!(import("x.xer",xer().replace("2027-01-04 12:00","INVALID").as_bytes()).is_err());
        assert!(import("x.xml",format!("<!DOCTYPE Project [<!ENTITY x SYSTEM 'file:///etc/passwd'>]>{XML}").as_bytes()).is_err());
    }
}
