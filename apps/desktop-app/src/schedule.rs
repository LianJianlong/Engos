use super::*;
use std::collections::VecDeque;

// Match eng-constraints: earliest start = predecessor finish + lag (same-day handoff at zero).
pub(super) fn plan(items: &[EngineeringEntity]) -> Result<Vec<(i32, i32, i32)>, String> {
    let n = items.len();
    if n == 0 {
        return Err("没有施工任务".into());
    }
    let index: BTreeMap<_, _> = items.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
    if index.len() != n {
        return Err("构件 ID 重复".into());
    }
    let mut next = vec![Vec::new(); n];
    let mut incoming = vec![0; n];
    let mut queue = VecDeque::new();
    let mut span = vec![0i64; n];
    let mut start = vec![1i64; n];
    for (i, e) in items.iter().enumerate() {
        let t = &e.time;
        if t.start_day < 1 || t.end_day < t.start_day {
            return Err(format!("{} 的起止日无效", e.name));
        }
        span[i] = i64::from(t.end_day - t.start_day);
        for id in &t.predecessors {
            let &j = index
                .get(id)
                .ok_or_else(|| format!("{} 缺少前置任务 {}", e.name, id))?;
            next[j].push(i);
            incoming[i] += 1;
        }
        if incoming[i] == 0 {
            queue.push_back(i)
        }
    }
    let mut order = Vec::new();
    let mut finish = 1;
    while let Some(i) = queue.pop_front() {
        order.push(i);
        let end = start[i] + span[i];
        if end > i64::from(i32::MAX) {
            return Err("依赖链超出工期范围".into());
        }
        finish = finish.max(end);
        for &j in &next[i] {
            start[j] = start[j].max(end + i64::from(items[j].time.lag_days));
            incoming[j] -= 1;
            if incoming[j] == 0 {
                queue.push_back(j)
            }
        }
    }
    if order.len() != n {
        return Err("工期依赖存在循环，请检查前置任务".into());
    }
    let mut latest = vec![finish; n];
    for i in order.into_iter().rev() {
        for &j in &next[i] {
            latest[i] = latest[i].min(latest[j] - i64::from(items[j].time.lag_days));
        }
        latest[i] -= span[i];
    }
    Ok((0..n)
        .map(|i| {
            (
                start[i] as i32,
                (start[i] + span[i]) as i32,
                (latest[i] - start[i]) as i32,
            )
        })
        .collect())
}

impl EngCraftDesktopApp {
    pub(super) fn schedule_action(&mut self, apply: bool) {
        if self.activity_mode(){self.activity_replan();return;}
        let rows = match plan(&self.doc.entities) {
            Ok(v) => v,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        let duration = rows.iter().map(|r| r.1).max().unwrap();
        let mut report=format!("最早完工 D{duration} · ★ 零总时差 · 并行任务可同时开工\n前置完工日 + 滞后天数 = 最早交接日。未考虑资源限制。\n");
        let mut changed = false;
        for (e, &(s, f, slack)) in self.doc.entities.iter().zip(&rows) {
            if (s, f) != (e.time.start_day, e.time.end_day) {
                if apply && e.locked_by.is_some() {
                    self.notify("计划涉及锁定构件，未修改工期", true);
                    return;
                }
                changed = true;
            }
            report += &format!(
                "{} {} · D{}–{} → D{s}–{f} · 总时差 {slack} 天\n",
                if slack == 0 { "★" } else { " " },
                e.name,
                e.time.start_day,
                e.time.end_day
            );
        }
        if apply && changed {
            for (e, (s, f, _)) in self.doc.entities.iter_mut().zip(rows) {
                e.time.start_day = s;
                e.time.end_day = f;
            }
            self.motion4d_state.loaded_entity_id = None;
            self.recompute_all();
        }
        self.show_report(
            if apply {
                "依赖排程结果"
            } else {
                "关键路径预览"
            },
            report,
        );
    }
}
#[test]
fn parallel_paths_lag_and_invalid_graphs() {
    let mut app = EngCraftDesktopApp::initial();
    app.doc.entities.truncate(3);
    let v = &mut app.doc.entities;
    for e in v.iter_mut() {
        e.time.start_day = 2;
        e.time.end_day = 4;
        e.time.predecessors.clear();
        e.time.lag_days = 1;
    }
    let id = v[0].id;
    v[2].time.predecessors.push(id);
    assert_eq!(plan(v).unwrap(), [(1, 3, 0), (1, 3, 3), (4, 6, 0)]);
    let id = v[2].id;
    v[0].time.predecessors.push(id);
    assert!(plan(v).is_err());
    v[0].time.predecessors = vec![Uuid::new_v4()];
    let rev = app.doc.revision;
    app.schedule_action(true);
    assert_eq!(app.doc.revision, rev);
    assert_eq!(app.doc.entities[0].time.start_day, 2);
    app.doc.entities[0].time.predecessors.clear();
    app.schedule_action(false);
    assert_eq!(app.doc.revision, rev);
    app.schedule_action(true);
    app.schedule_action(true);
    assert_eq!(app.doc.revision, rev + 1);
    assert_eq!(app.doc.entities[2].time.end_day, 6);
}
