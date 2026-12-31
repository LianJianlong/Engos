use super::*;
mod project_review;
mod issue_register;
pub(super) use project_review::AuditUi;
use std::fmt::Write;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl EngCraftDesktopApp {
    pub(crate) fn audit_html(&self) -> String {
        let mut html = String::from(
            r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>Engos 工程审计</title>
<style>body{font:15px/1.6 system-ui,sans-serif;color:#142c41;max-width:980px;margin:32px auto;padding:0 16px}
h1,h2{line-height:1.3}h2{font-size:18px;border-bottom:2px solid #14695e;margin-top:30px}
table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums}td,th{padding:6px;border-bottom:1px solid #ccd6dd;text-align:left;overflow-wrap:anywhere}th{background:#edf4f6}
tr{break-inside:avoid}h2{break-after:avoid}.warn{color:#a63616}small{color:#4d6574}@page{size:A4;margin:16mm}@media print{body{margin:0;padding:0;font-size:11px}}</style>
<body><small>ENGOS　/　10　工程审计 · 实时 / 非冻结</small>"#,
        );
        let doc = &self.doc;
        let c = &self.cost;
        let rule = &self.constraints;
        let currency = c.currency.code();
        let sum: Decimal = c.boq_lines.iter().map(|l| l.line_total).sum();
        let incomplete=!c.pricing_issues.is_empty()||!self.qto.unclassified_draft_ids.is_empty()||c.boq_lines.is_empty();
        let cash: Decimal = rule.cash_flow_s_curve.iter().map(|p| p.period_cost).sum();
        writeln!(
            html,
            "<h1>{}</h1><p>{} · Rev {} · {} UTC</p>",
            escape(&doc.project_name),
            escape(&doc.project_code),
            doc.revision,
            Utc::now().format("%F %R")
        )
        .unwrap();
        writeln!(html,"<p>构件 {} 件　清单 {} 行　排期 {} 天　计费 {} 天　{}计费</p><h2>含税总价　{} {}</h2><p>直接费 {}　间接及附加费 {}　税额 {}</p><p>清单合计与直接费差额 {}　现金流与含税总价差额 {}</p>",doc.entities.len(),c.boq_lines.len(),self.qto.schedule_days,doc.costing_config.billing_days(&self.qto),if doc.costing_config.follow_schedule{"按排期"}else{"固定天数"},currency,c.grand_total_incl_tax,c.direct_cost_total,c.indirect_and_fees_total,c.tax_total,sum-c.direct_cost_total,cash-c.grand_total_incl_tax).unwrap();
        if incomplete{html.push_str("<p class=warn>上述仅为已计价部分，不能作为完整预算。</p>");}
        for e in &c.pricing_issues{writeln!(html,"<p class=warn>{}</p>",escape(e)).unwrap();}
        writeln!(html,"<h2>独立碳估算</h2><p>{} tCO2e · 模型原材料估算及有依据独立复合子项，非产品EPD认证。</p>",c.total_embodied_carbon_tco2e).unwrap();
        for e in &c.carbon_issues{writeln!(html,"<p class=warn>{}</p>",escape(e)).unwrap();}
        if !c.carbon_authority_complete(){html.push_str("<p class=warn>碳来源待核：仅试算；不得作为权威审计通过。</p>");}
        for e in c.carbon_authority_issues(){writeln!(html,"<p class=warn>{}</p>",escape(&e)).unwrap();}
        for l in &c.carbon_lines{if let Some(source)=&l.authority{writeln!(html,"<p>{} · {}</p><pre>{}</pre>",escape(&l.line_id),escape(&l.source),escape(&serde_json::to_string_pretty(source).unwrap_or_default())).unwrap();}}
        if let Some(r)=&self.qto.precision{
            writeln!(html,"<h2>项目数量精度 / 同类汇总</h2><p>精确量、显示量及实际计费量分离；源几何未因精度政策修改。</p><pre>{}</pre>",escape(&serde_json::to_string_pretty(r).unwrap_or_default())).unwrap();
        }
        html.push_str("<h2>独立复合清单子项及依据</h2>");
        for l in self.qto.lines.iter().filter(|l|l.composite_trace.is_some()){
            writeln!(html,"<p>{} · {} · {} {}</p><pre>{}</pre>",escape(&l.line_id),escape(&l.description),l.billable_quantity,escape(&l.unit),escape(&serde_json::to_string_pretty(&l.composite_trace).unwrap_or_default())).unwrap();
        }
        html.push_str("<h2>项目配置阈值及依据</h2>");
        if !doc.audit_rules.iter().any(|r|r.enabled){html.push_str("<p>未启用项目阈值，不代表全部通过。</p>");}
        for r in &doc.audit_rules{writeln!(html,"<p>{} · {} v{} · {} ≤ {} {} · {} · {}</p>",escape(&r.title),escape(&r.id),r.version,escape(&r.metric),r.max_limit,escape(&r.unit),if r.enabled{"启用"}else{"停用"},escape(&r.evidence)).unwrap();}
        let ext=self.external_audit_evidence();
        writeln!(html,"<h2>独立导入施工场景证据</h2><p>采样结果不是连续安全证明。</p><pre>{}</pre>",escape(&serde_json::to_string_pretty(&ext).unwrap_or_default())).unwrap();
        let stale: Vec<_> = doc.entities.iter().filter(|e| ["cad.source_sketch_stale","cad.feature_dependency_stale"].iter().any(|k|e.property_overrides.get(*k).is_some_and(|v|v=="true"))).collect();
        if !stale.is_empty() {
            html.push_str("<h2 class=warn>草图或特征依赖待复核 · 工程量需复核</h2><p>下列构件仍为已提交实体，未自动按新来源或依赖重建。</p><ul>");
            for e in stale { writeln!(html, "<li>{} · {}</li>", escape(&e.name), e.id).unwrap(); }
            html.push_str("</ul>");
        }
        let feature_reviews:Vec<_>=doc.model_features.iter().filter(|f|f.applied&&f.review_reason.is_some()).collect();
        if !feature_reviews.is_empty(){html.push_str("<h2 class=warn>特征历史待复核</h2><ul>");for f in feature_reviews{writeln!(html,"<li>{} · {} · {}</li>",escape(&f.title),f.id,escape(f.review_reason.as_deref().unwrap_or(""))).unwrap();}html.push_str("</ul>");}
        let mut replay_events=Vec::new();
        for f in &doc.model_features {
            for v in &f.prior_versions{if let Some(a)=&v.replay_audit{replay_events.push((v.committed_revision,f.id,v.version,a,v.outputs.first().map(|o|o.net_volume_m3.as_str()).unwrap_or("—")));}}
            if let Some(a)=&f.replay_audit{replay_events.push((f.committed_revision,f.id,f.version,a,f.outputs.first().map(|o|o.net_volume_m3.as_str()).unwrap_or("—")));}
        }
        if !replay_events.is_empty(){
            replay_events.sort_by_key(|e|(e.0,e.1,e.2));
            html.push_str("<h2>特征重建与历史还原记录</h2><table><thead><tr><th>工程修订<th>特征/版本<th>操作<th>触发特征<th>还原源版本<th>该版本净量 m³<tbody>");
            for (rev,id,version,a,volume) in replay_events{writeln!(html,"<tr><td>R{}<td>{} / v{}<td>{}<td>{}<td>{}<td>{}</tr>",rev,id,version,escape(&a.action),a.trigger_feature_id,a.restored_from_version.map(|v|format!("v{v}")).unwrap_or_else(||"—".into()),escape(volume)).unwrap();}
            html.push_str("</tbody></table><p>上述为历史版本计量，不代表当前QTO；还原形成新版本，不覆盖旧记录。</p>");
        }
        html.push_str("<h2>规则检查</h2><table><thead><tr><th>结果<th>规则<th>实际值<th>阈值<th>说明</thead><tbody>");
        for r in &rule.checks {
            writeln!(
                html,
                "<tr><td>{}<td>{}<td>{}<td>{}<td>{}</tr>",
                if r.passed {
                    "通过"
                } else {
                    "<b class=warn>复核</b>"
                },
                escape(&r.title),
                escape(&r.actual_value),
                escape(&r.threshold),
                escape(&r.message)
            )
            .unwrap();
        }
        html.push_str("</tbody></table><h2>旧构件时段实体干涉与候选</h2>");
        let mut pairs = rule
            .clashes
            .iter()
            .filter(|p| p.severity == "HARD_CLASH")
            .peekable();
        if pairs.peek().is_none() {
            html.push_str("<p>已建模范围内未发现同时存在相交或候选</p>");
        }
        for p in pairs {
            writeln!(
                html,
                "<p>{} × {}　{}　重叠或上界 {} m³</p>",
                escape(&p.entity_a_name),
                escape(&p.entity_b_name),escape(p.basis.label()),
                p.overlap_volume_m3
            )
            .unwrap();
        }
        writeln!(
            html,
            "<h2>未赋码构件（{}）</h2><ul>",
            self.qto.unclassified_draft_names.len()
        )
        .unwrap();
        for n in &self.qto.unclassified_draft_names {
            writeln!(html, "<li>{}</li>", escape(n)).unwrap();
        }
        html.push_str("</ul><h2>旧构件时段现金流（非导入计划）</h2><table><thead><tr><th>周期<th>活跃构件<th>当期金额<th>累计金额</thead><tbody>");
        for m in &rule.cash_flow_s_curve {
            writeln!(
                html,
                "<tr><td>{}<td>{}<td>{}<td>{}</tr>",
                escape(&m.label),
                m.active_entity_count,
                m.period_cost,
                m.cumulative_cost
            )
            .unwrap();
        }
        html.push_str("</tbody></table><p>旧施工时段检查与独立导入场景采样分开；未证实几何不能宣称安全。未赋码构件未计价。本报告用于内部复核，不能替代专业审查。</p></body></html>");
        html
    }
    pub(super) fn export_audit(&mut self) {
        self.refresh_document();
        self.save_export_file(
            &format!("audit_rev_{}.html", self.doc.revision),
            self.audit_html().as_bytes(),
        );
    }
}

#[test]
fn report_escapes_project_data() {
    let mut a = EngCraftDesktopApp::initial();
    a.doc.project_name = "<script>A&B</script>".into();
    let html = a.audit_html();
    assert!(html.contains("&lt;script&gt;A&amp;B&lt;/script&gt;"));
    assert!(!html.contains("<script>"));
    assert!(html.contains(&a.cost.grand_total_incl_tax.to_string()));
}

#[cfg(test)]
pub(crate) fn install_fixture_project_rules(a:&mut EngCraftDesktopApp){
 a.doc.audit_rules=vec![eng_constraints::CustomRuleSpec{id:"fixture-budget".into(),title:"Synthetic Budget Cap".into(),metric:"grand_total_incl_tax".into(),max_limit:rust_decimal_macros::dec!(1000),version:1,unit:a.cost.currency.code().into(),evidence:"Synthetic acceptance only".into(),enabled:true},eng_constraints::CustomRuleSpec{id:"fixture-carbon".into(),title:"Synthetic Carbon Cap".into(),metric:"total_carbon_tco2e".into(),max_limit:rust_decimal_macros::dec!(1),version:1,unit:"tCO2e".into(),evidence:"Synthetic acceptance only".into(),enabled:true}];
}
