//! Local, version-bound RFQ / returned CSV workflow. No external message,
//! supplier contact, network upload or inferred rate. Only reviewed work rows.
use super::*;
use std::io::Read;
use std::path::Path;
const MAX_BYTES:usize=2*1024*1024;
const MAX_ROWS:usize=2048;
const SCHEMA:&str="ENGOS-WS11-RFQ-1";
const NAME:&str="nrm2-ws11-rfq-template.csv";
const HEADER:[&str;19]=["schema","project_id","scope_sha256","scope_state","pending_count","group_id","basis_sha256","item","description_en","description_zh","source_uuids","unit","bq_quantity","currency","action","rate","quote_source","quote_date","valid_through"];
#[derive(Clone,Debug,Serialize)]
pub(super) struct Evidence{pub schema:&'static str,pub filename:String,pub file_sha256:String,pub scope_sha256:String,pub rows:usize,pub updated:usize,pub skipped:usize}
struct Rfq{lines:Vec<Line>,scope_sha:String,project:String,currency:Currency,pending:usize}
fn err(s:&str)->String{s.into()}
fn safe(v:&str)->String{if v.trim_start().starts_with(['=','+','-','@']){format!("'{v}")}else{v.into()}}
fn encode(rows:&[Vec<String>])->Vec<u8>{let mut out=String::from("\u{FEFF}");for r in rows{out.push_str(&r.iter().map(|x|format!("\"{}\"",x.replace('"',"\"\""))).collect::<Vec<_>>().join(","));out.push_str("\r\n");}out.into_bytes()}
// Deliberately strict RFC4180-style UTF-8 CSV: comma separator, doubled
// quotes, optional BOM, CRLF/LF. No spreadsheet execution or formula import.
fn parse(raw:&[u8])->Result<Vec<Vec<String>>,String>{
 if raw.len()>MAX_BYTES{return Err(err("RFQ exceeds 2 MiB / 询价文件超限"));}let text=std::str::from_utf8(raw).map_err(|_|"RFQ must be UTF-8 CSV / 须UTF-8 CSV")?.trim_start_matches('\u{FEFF}');
 let mut rows=vec![];let mut row=vec![];let mut field=String::new();let(mut quoted,mut closed)=(false,false);let mut chars=text.chars().peekable();
 while let Some(c)=chars.next(){if c=='\0'{return Err(err("Invalid CSV control character / CSV控制字符无效"));}
  if quoted{if c=='"'{if chars.peek()==Some(&'"'){chars.next();field.push('"');}else{quoted=false;closed=true;}}else{field.push(c);}continue;}
  match c{
   '"' if field.is_empty()&&!closed=>quoted=true,
   '"'=>return Err(err("Malformed quoted CSV / CSV引号异常")),
   ','=>{row.push(std::mem::take(&mut field));closed=false;if row.len()>HEADER.len(){return Err(err("RFQ columns changed / 询价表列已变"));}},
   '\r'|'\n'=>{if c=='\r'&&chars.peek()==Some(&'\n'){chars.next();}row.push(std::mem::take(&mut field));closed=false;rows.push(std::mem::take(&mut row));if rows.len()>MAX_ROWS+1{return Err(err("RFQ exceeds 2048 rows / 询价表行数超限"));}},
   _ if closed=>return Err(err("Unexpected characters after quoted CSV / CSV引号后字符异常")),
   _=>field.push(c),
  }
 }
 if quoted{return Err(err("Unclosed CSV quote / CSV引号未闭合"));}
 if closed||!field.is_empty()||!row.is_empty(){row.push(field);rows.push(row);}
 if rows.len()>MAX_ROWS+1||rows.first().is_none_or(|r|r.iter().map(String::as_str).ne(HEADER)){return Err(err("RFQ schema/header mismatch / 询价表格式或表头不符"));}
 if rows.iter().any(|r|r.len()!=HEADER.len()){return Err(err("RFQ columns changed / 询价表列已变"));}Ok(rows)
}
fn read(path:&str)->Result<(String,Vec<u8>),String>{let p=Path::new(path.trim());let name=p.file_name().and_then(|v|v.to_str()).ok_or("Choose local quote CSV / 请选择本地报价CSV")?;if !name.to_ascii_lowercase().ends_with(".csv"){return Err(err("Only local UTF-8 .csv / 仅本地UTF-8 CSV"));}if !std::fs::metadata(p).map_err(|_|"Cannot inspect local CSV / 无法检查CSV")?.is_file(){return Err(err("Quote CSV must be regular file / 报价须为普通CSV文件"));}let f=std::fs::File::open(p).map_err(|_|"Cannot open local quote CSV / 无法打开本地报价CSV")?;if !f.metadata().map_err(|_|"Cannot inspect local CSV / 无法检查CSV")?.is_file(){return Err(err("Quote CSV must be regular file / 报价须为普通CSV文件"));}let mut b=vec![];f.take((MAX_BYTES+1)as u64).read_to_end(&mut b).map_err(|_|"Cannot read quote CSV / 无法读取报价CSV")?;if b.len()>MAX_BYTES{return Err(err("RFQ exceeds 2 MiB / 询价文件超限"));}Ok((name.into(),b))}
impl Rfq{
 fn state(&self)->&'static str{if self.pending==0{"REVIEWED_WS11_SCOPE_ONLY"}else{"PARTIAL_WS11_SCOPE_ONLY"}}
 fn fixed(&self,l:&Line)->Vec<String>{let w=&l.work;vec![SCHEMA.into(),safe(&self.project),self.scope_sha.clone(),self.state().into(),self.pending.to_string(),w.id.clone(),w.basis.clone(),w.item.to_string(),safe(&w.en),safe(&w.zh),w.ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(";"),w.unit.clone(),w.quantity.normalize().to_string(),self.currency.code().into()]}
 fn template(&self)->Result<Vec<u8>,String>{let mut rows=vec![HEADER.iter().map(|x|(*x).to_owned()).collect()];for l in &self.lines{let mut a=self.fixed(l);a.extend(vec![String::new();5]);rows.push(a);}let b=encode(&rows);if b.len()>MAX_BYTES{return Err(err("RFQ exceeds 2 MiB / 询价文件超限"));}Ok(b)}
 fn returned(&self,raw:&[u8],name:String,entities:&[EngineeringEntity])->Result<(Vec<Quote>,Evidence),String>{let rows=parse(raw)?;let mut seen=std::collections::BTreeSet::new();let mut quotes=vec![];let mut skipped=0;let today=Utc::now().date_naive();
  for r in &rows[1..]{let l=self.lines.iter().find(|l|l.work.id==r[5]).ok_or("Unknown or removed full work group ID / 未知或已删除完整组号")?;if !seen.insert(&r[5]){return Err(err("Duplicate RFQ group / 询价工作项重复"));}let expected=self.fixed(l);
   if r[..12]!=expected[..12]||r[13]!=expected[13]||Decimal::from_str_exact(&r[12]).ok()!=Some(l.work.quantity){return Err(err("Stale or changed RFQ basis/columns; export new template / 询价基准或固定列变化；重导样表"));}
   let fields=&r[14..];if fields.iter().all(|v|v.trim().is_empty()){skipped+=1;continue;}
   if l.work.ids.iter().any(|id|entities.iter().any(|e|e.id==*id&&e.locked_by.is_some())){return Err(err("Locked component / 构件锁定"));}
   let rate=match fields[0].trim(){"QUOTE"=>Some(Decimal::from_str_exact(fields[1].trim()).map_err(|_|"Invalid rate / 单价无效")?),"WITHDRAW" if fields[1].trim().is_empty()=>None,_=>return Err(err("Use QUOTE with rate or WITHDRAW with blank rate / 填QUOTE及单价或WITHDRAW且单价留空"))};
   let source=fields[2].trim();if source.is_empty()||source.contains(['\n','\r','\0'])||source.starts_with(['=','+','-','@']){return Err(err("Quote source must be plain text / 报价来源须为普通文本"));}
   let q=Quote{id:l.work.id.clone(),basis:l.work.basis.clone(),currency:self.currency,unit:l.work.unit.clone(),rate,source:source.into(),date:date(fields[3].trim())?,valid_until:date(fields[4].trim())?};if !valid(&q,&l.work,self.currency,today){return Err(err("Invalid unit, rate, source or dates / 单位、单价、来源或有效期异常"));}quotes.push(q);if quotes.len()>256{return Err(err("At most 256 groups per batch / 每批最多256项"));}
  }
  if quotes.is_empty(){return Err(err("No updated quote rows / 无更新报价行"));}
  let evidence=Evidence{schema:SCHEMA,filename:name,file_sha256:eng_bundle::sha256_bytes(raw),scope_sha256:self.scope_sha.clone(),rows:rows.len()-1,updated:quotes.len(),skipped};Ok((quotes,evidence))
 }
}
impl EngCraftDesktopApp{
 fn rfq_basis(&self)->Result<Rfq,String>{if self.doc.costing_config.standard_pack_id!="rics-nrm-intl"{return Err(err("Confirm NRM2 work-item rate coverage / 确认独立报价范围"));}let m=nrm2::report(&self.doc.entities,&self.doc.property_library);let x=self.nrm2_extra_report();let lines=self.nrm2_price_lines(&m,&x);if lines.is_empty()||lines.len()>MAX_ROWS{return Err(err("No scoped groups or above 2048 / 无已核组或超2048项"));}let project=self.doc.project_id.clone();let currency=self.doc.costing_config.display_currency;let pending=m.pending.len()+x.pending.len();let register_revision=self.doc.cost_audit.iter().rev().find(|r|r["operation"]=="nrm2_group_quote_v1").map(|r|&r["id"]);let scope_sha=sha(&(&project,currency,register_revision,&m.pending,&x.pending,&lines));Ok(Rfq{lines,scope_sha,project,currency,pending})}
 fn rfq_export(&mut self)->Result<(),String>{if self.nrm2_price_pending()||self.quote_other_pending(){return Err(err("Confirm or cancel other candidate / 先处理其他候选"));}let b=self.rfq_basis()?.template()?;std::fs::create_dir_all(&self.export_dir).map_err(|e|e.to_string())?;let file=self.export_dir.join(NAME);recovery::write_new(&file,&b).map_err(|_|"RFQ template already exists or cannot be written / 询价样表已存在或无法写入；原文件保留")?;self.notify("已新建询价样表；旧文件不会覆盖",false);Ok(())}
 fn rfq_preview(&mut self)->Result<(),String>{if self.nrm2_price_pending()||self.quote_other_pending(){return Err(err("Confirm or cancel other candidate / 先处理其他候选"));}let u=&self.qto_cost_state.nrm2_price;if !u.confirmed{return Err(err("Confirm NRM2 work-item rate coverage / 确认独立报价范围"));}if !u.table.trim().is_empty(){return Err(err("Clear or confirm manual quote draft first / 先清除或确认手工报价草稿"));}let(name,bytes)=read(&u.rfq_path)?;let(q,e)=self.rfq_basis()?.returned(&bytes,name,&self.doc.entities)?;let p=Preview{signature:self.quote_sig(),quotes:q,import:Some(e)};self.qto_cost_state.nrm2_price.preview=Some(p);Ok(())}
 pub(super) fn rfq_file_current(&self,e:&Evidence)->bool{read(&self.qto_cost_state.nrm2_price.rfq_path).is_ok_and(|(name,b)|name==e.filename&&eng_bundle::sha256_bytes(&b)==e.file_sha256)}
 pub(super) fn rfq_panel(&mut self,ui:&mut Ui){let en=crate::localize::english(ui.ctx());let t=|zh:&'static str,en_s:&'static str|if en{en_s}else{zh};
  egui::CollapsingHeader::new(t("询价 / 回价 CSV","RFQ / returned quote CSV")).id_salt("nrm2_rfq_csv").show(ui,|ui|{
   ui.small(t("仅本机已核范围。Excel编辑最后5列：QUOTE+单价或WITHDRAW+空单价；空行不改旧价。固定列及组版本勿改。日期YYYY-MM-DD，UTF-8逗号CSV。","Local reviewed scope only. Edit final five columns in Excel: QUOTE+rate or WITHDRAW+blank rate; blank rows keep existing quotes. Do not edit fixed columns. Dates YYYY-MM-DD, UTF-8 comma CSV."));
   let pending=self.nrm2_price_pending();if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出NRM2询价CSV",!pending,false).clicked(){self.qto_cost_state.nrm2_price.error=self.rfq_export().err();}
   ui.add_enabled_ui(!pending,|ui|{ui.add(egui::TextEdit::singleline(&mut self.qto_cost_state.nrm2_price.rfq_path).desired_width(ui.available_width()).hint_text(t("本地回价CSV完整路径","Local returned CSV path")));});
   if crate::icons::action_button(ui,SwIcon::OpenFolder,"预览导入NRM2回价CSV",!pending,false).clicked(){self.qto_cost_state.nrm2_price.error=self.rfq_preview().err();}
   if let Some(e)=self.qto_cost_state.nrm2_price.preview.as_ref().and_then(|p|p.import.as_ref()){ui.small(format!("{} · {} {} · {} {} · SHA {:.12}",e.filename,t("更新","Updates"),e.updated,t("跳过","Skipped"),e.skipped,e.file_sha256));ui.small(t("确认时重新核验文件SHA；原文件变化则保留候选并拒绝写入。","File SHA is rechecked on confirmation; changed source is refused without losing candidate."));}
  });
 }
}

#[cfg(test)]
mod tests{
 use super::*;use rust_decimal_macros::dec;
 use crate::compact_ui_tests::{full_click,capture_context};
 fn fixture()->EngCraftDesktopApp{let mut a=EngCraftDesktopApp::blank();let seed=seed::build_seed_project();let mut e=seed.entities.iter().find(|e|e.category==EntityCategory::BimWall).unwrap().clone();let mut mat=seed.property_library.get("mat-concrete-c35").unwrap().clone();mat.id="synthetic-r17q-concrete".into();mat.name="C35/45 concrete only".into();mat.cost.unit="m3".into();e.id=Uuid::new_v4();e.name="S1 4×3×0.3".into();e.category=EntityCategory::BimSlab;e.origin=FixedPoint3D::ORIGIN;e.dims=ExactDimension3D::from_mm(4000,3000,300);e.openings.clear();e.cylinder=None;e.property_overrides.clear();e.param_bindings=Default::default();e.property_id=Some(mat.id.clone());if let TagClassification::Classified{ref mut cbs,..}=e.classification{cbs.unit="m3".into();cbs.composite_recipe=None;}
  let b=nrm2::bind(&e,&mat,nrm2::Inputs{kind:nrm2::Kind::Slab,grade:"C35/45".into(),location:"L01 A".into(),location_class:nrm2::Location::Super,concrete:nrm2::Concrete::ReinforcedLe5,spec:"Synthetic C-01, rev \"A\"".into(),scope_confirmed:true,rate_confirmed:false}).unwrap();e.property_overrides.insert(nrm2::KEY.into(),serde_json::to_string(&b).unwrap());
  let x=nrm2_extra::bind(&e,&mat,nrm2_extra::Input{import:None,bbs_ref:"Synthetic BBS S-01".into(),mass_ref:"Synthetic nominal table".into(),bars:vec![nrm2_extra::Bar{mark:"S01".into(),steel:nrm2_extra::Steel::High,grade:"B500B".into(),diameter_mm:16,form:nrm2_extra::Form::Straight,count:10,cut_length_mm:dec!(4000),kg_per_m:dec!(1.58),deformed:true,restriction:String::new()}],face:nrm2_extra::Face::SlabSoffit,form_ref:"Synthetic formwork F-01".into(),propping_mm:Some(dec!(3200)),formed_opening_ids:vec![],confirmed:true}).unwrap();e.property_overrides.insert(nrm2_extra::KEY.into(),serde_json::to_string(&x).unwrap());a.doc.property_library.profiles.insert(mat.id.clone(),mat);a.doc.entities=vec![e];a.doc.costing_config.standard_pack_id="rics-nrm-intl".into();a.doc.costing_config.display_currency=Currency::USD;a.recompute_all();a.switch_module(ModuleId::Costing);a
 }
 fn fill(rows:&mut[Vec<String>],units:&[(&str,&str,&str)]){let today=Utc::now().date_naive();let until=today+chrono::Duration::days(30);for r in &mut rows[1..]{if let Some((_,action,rate))=units.iter().find(|(u,_,_)|*u==r[11]){r[14]=(*action).into();r[15]=(*rate).into();r[16]="Synthetic quote Q-01, rev \"A\"".into();r[17]=today.to_string();r[18]=until.to_string();}}}
 #[test]
 fn r17q_actual_local_rfq_roundtrip_partial_withdraw_stale_and_file_sha(){
  let mut a=fixture();let ctx=egui::Context::default();install_solidworks_theme(&ctx);let source=a.doc.entities.clone();let legacy=a.cost.direct_cost_total;let pre=a.nrm2_schedule();assert_eq!(pre.unpriced,3);assert_eq!(pre.prices.iter().map(|l|(&l.work.unit,l.work.quantity)).collect::<Vec<_>>().len(),3);
  let dir=std::env::temp_dir().join(format!("r17q-{}",Uuid::new_v4()));a.export_dir=dir.clone();full_click(&mut a,&ctx,"NRM2 工作项计价");full_click(&mut a,&ctx,"询价 / 回价 CSV");full_click(&mut a,&ctx,"导出NRM2询价CSV");let temp=dir.join(NAME);let template=std::fs::read(&temp).unwrap();assert_eq!(template,a.rfq_basis().unwrap().template().unwrap());full_click(&mut a,&ctx,"导出NRM2询价CSV");assert_eq!(std::fs::read(&temp).unwrap(),template);assert!(a.qto_cost_state.nrm2_price.error.as_ref().is_some_and(|e|e.contains("already exists")));let mut rows=parse(&template).unwrap();assert_eq!(rows.len(),4);assert!(rows[1..].iter().all(|r|r[14..].iter().all(String::is_empty)));assert_eq!(rows[1..].iter().map(|r|(r[11].as_str(),r[12].as_str())).collect::<Vec<_>>(),vec![("m3","4"),("m2","12"),("t","0.06")]);capture_context(&mut a,&ctx,"R17Q_zh_template");
  fill(&mut rows,&[("m3","QUOTE","120"),("m2","QUOTE","40")]);let returned=encode(&rows);let file=dir.join("returned.csv");std::fs::write(&file,&returned).unwrap();a.qto_cost_state.nrm2_price.rfq_path=file.display().to_string();a.qto_cost_state.nrm2_price.confirmed=true;
  // Refuse malformed and version-altered, preserve empty register and draft.
  for (col,value) in [(7,"99"),(13,"EUR"),(6,"wrong-sha"),(12,"99"),(18,"2000-01-01")]{let mut bad=rows.clone();bad[1][col]=value.into();std::fs::write(&file,encode(&bad)).unwrap();assert!(a.rfq_preview().is_err());assert!(a.doc.cost_audit.is_empty());}
  let mut dup=rows.clone();dup.push(rows[1].clone());std::fs::write(&file,encode(&dup)).unwrap();assert!(a.rfq_preview().is_err());std::fs::write(&file,&returned).unwrap();
  a.qto_cost_state.nrm2_price.table="manual draft".into();assert!(a.rfq_preview().is_err());assert_eq!(a.qto_cost_state.nrm2_price.table,"manual draft");a.qto_cost_state.nrm2_price.table.clear();
  a.doc.entities[0].locked_by=Some("reviewer".into());assert!(a.rfq_preview().is_err());a.doc.entities[0].locked_by=None;
  full_click(&mut a,&ctx,"预览导入NRM2回价CSV");assert!(a.quote_current());assert_eq!(a.nrm2_schedule().unpriced,3);capture_context(&mut a,&ctx,"R17Q_zh_partial_preview");full_click(&mut a,&ctx,"取消NRM2报价");assert!(!a.nrm2_price_pending());assert!(a.doc.cost_audit.is_empty());
  full_click(&mut a,&ctx,"预览导入NRM2回价CSV");let mut changed=rows.clone();changed[1][15]="125".into();std::fs::write(&file,encode(&changed)).unwrap();full_click(&mut a,&ctx,"确认NRM2报价");assert!(a.nrm2_price_pending());assert!(a.doc.cost_audit.is_empty());capture_context(&mut a,&ctx,"R17Q_zh_file_changed");full_click(&mut a,&ctx,"取消NRM2报价");std::fs::write(&file,&returned).unwrap();full_click(&mut a,&ctx,"预览导入NRM2回价CSV");full_click(&mut a,&ctx,"确认NRM2报价");assert_eq!(a.nrm2_schedule().priced_subtotal,dec!(960));assert_eq!(a.nrm2_schedule().unpriced,1);let first=a.doc.cost_audit[0].clone();assert_eq!(first["rfq_import"]["file_sha256"],eng_bundle::sha256_bytes(&returned));assert_eq!(first["rfq_import"]["updated"],2);assert_eq!(first["rfq_import"]["skipped"],1);assert_eq!(a.cost.direct_cost_total,legacy);
  // Old template stale after newer quote register; new template supports explicit revision/withdrawal.
  a.qto_cost_state.nrm2_price.confirmed=true;assert!(a.rfq_preview().is_err());std::fs::remove_file(&temp).unwrap();full_click(&mut a,&ctx,"导出NRM2询价CSV");let second_template=std::fs::read(&temp).unwrap();let mut second=parse(&second_template).unwrap();fill(&mut second,&[("m2","WITHDRAW",""),("t","QUOTE","1500")]);let second_return=encode(&second);std::fs::write(&file,&second_return).unwrap();full_click(&mut a,&ctx,"预览导入NRM2回价CSV");assert!(a.quote_current());full_click(&mut a,&ctx,"确认NRM2报价");assert_eq!(a.nrm2_schedule().priced_subtotal,dec!(570));assert_eq!(a.nrm2_schedule().unpriced,1);assert_eq!(a.doc.cost_audit[0],first);assert!(a.nrm2_schedule().prices.iter().any(|l|l.work.unit=="m2"&&l.state=="WITHDRAWN"));
  std::fs::remove_file(&temp).unwrap();full_click(&mut a,&ctx,"导出NRM2询价CSV");let third_template=std::fs::read(&temp).unwrap();let mut third=parse(&third_template).unwrap();fill(&mut third,&[("m2","QUOTE","45")]);let third_return=encode(&third);std::fs::write(&file,&third_return).unwrap();a.qto_cost_state.nrm2_price.confirmed=true;full_click(&mut a,&ctx,"预览导入NRM2回价CSV");full_click(&mut a,&ctx,"确认NRM2报价");assert_eq!(a.nrm2_schedule().priced_subtotal,dec!(1110));assert_eq!(a.nrm2_schedule().unpriced,0);assert_eq!(a.doc.cost_audit[0],first);assert_eq!(a.doc.entities,source);assert_eq!(a.cost.direct_cost_total,legacy);capture_context(&mut a,&ctx,"R17Q_zh_all_priced");a.ui_lang=UiLang::EnUs;std::fs::remove_file(&temp).unwrap();full_click(&mut a,&ctx,"Export NRM2 RFQ CSV");assert_eq!(std::fs::read(&temp).unwrap(),a.rfq_basis().unwrap().template().unwrap());capture_context(&mut a,&ctx,"R17Q_en_all_priced");a.ui_lang=UiLang::ZhCn;
  let ecp=pack_ecp_bundle(&a.export_snapshot()).unwrap();let mut b=EngCraftDesktopApp::blank();b.replace_document(unpack_ecp_bundle(&ecp).unwrap().1);assert_eq!(b.nrm2_schedule().priced_subtotal,dec!(1110));assert_eq!(b.doc.cost_audit,a.doc.cost_audit);assert_eq!(b.doc.entities,source);b.doc.entities[0].dims.length=FixedLength::from_mm(4500);assert!(b.nrm2_schedule().unpriced>0||b.nrm2_schedule().measurement.pending.len()>0);assert!(b.rfq_basis().map_or(true,|x|x.returned(&third_return,"returned.csv".into(),&b.doc.entities).is_err()));
  if let Some(output)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE"){let d=std::path::PathBuf::from(output);std::fs::create_dir_all(&d).unwrap();for(n,bytes)in [("R17Q_template.csv",template),("R17Q_return_partial.csv",returned),("R17Q_template_revision2.csv",second_template),("R17Q_return_withdraw.csv",second_return),("R17Q_template_revision3.csv",third_template),("R17Q_return_final.csv",third_return),("R17Q_final.ecp",ecp)]{std::fs::write(d.join(n),bytes).unwrap();}for(n,bytes)in a.nrm2_output_files(){std::fs::write(d.join(n),bytes).unwrap();}}
  std::fs::remove_dir_all(dir).unwrap();
 }
 #[test]
 fn r17q_strict_csv_roundtrip_and_formula_refusal(){let a=fixture();let base=a.rfq_basis().unwrap();let rows=parse(&base.template().unwrap()).unwrap();assert_eq!(parse(&encode(&rows)).unwrap(),rows);assert!(parse(b"broken,header\n").is_err());assert!(parse(&[0xff]).is_err());let mut r=rows;fill(&mut r,&[("m3","QUOTE","120")]);r[1][16]="=1+1".into();assert!(base.returned(&encode(&r),"x.csv".into(),&a.doc.entities).is_err());r[1][16]="Valid source".into();r[1][15]="=120".into();assert!(base.returned(&encode(&r),"x.csv".into(),&a.doc.entities).is_err());r[1][15]="0".into();assert!(base.returned(&encode(&r),"x.csv".into(),&a.doc.entities).is_err());}
}
