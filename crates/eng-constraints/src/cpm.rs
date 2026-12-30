//! Deterministic daily acyclic CPM with generalized precedence.
//! Internal start boundaries are zero-based; finish boundaries exclusive;
//! public day ranges inclusive (duration = finish - start + 1).
use eng_bim::{ConstructionActivity,ActivityDependencyKind,ActivityTiming};
use std::collections::{BTreeMap,BTreeSet,VecDeque};
use uuid::Uuid;
pub const MAX_PLAN_DAY:i32=36500;
pub fn daily_cpm(tasks:&[(ConstructionActivity,i32)])->Result<Vec<ActivityTiming>,String>{
    let n=tasks.len();
    if n==0||n>1024{return Err("计划须含1–1024项活动".into());}
    let index:BTreeMap<Uuid,usize>=tasks.iter().enumerate().map(|(i,(t,_))|(t.id,i)).collect();
    if index.len()!=n||index.keys().any(Uuid::is_nil){return Err("活动UUID重复或无效".into());}
    let mut next=vec![Vec::<(usize,i64)>::new();n];let mut inbound=vec![0usize;n];let mut start=vec![0i64;n];let mut queue=VecDeque::new();
    for (j,(t,dj)) in tasks.iter().enumerate(){
        if t.name.trim().is_empty()||!(1..=MAX_PLAN_DAY).contains(dj)||!(1..=MAX_PLAN_DAY).contains(&t.not_before_day)||t.fixed_start_day.is_some_and(|v|!(t.not_before_day..=MAX_PLAN_DAY).contains(&v))||t.finish_by_day.is_some_and(|v|!(1..=MAX_PLAN_DAY).contains(&v)){
            return Err(format!("活动 {} 名称、日期或时长无效",t.name));
        }
        start[j]=i64::from(t.fixed_start_day.unwrap_or(t.not_before_day))-1;
        let mut seen=BTreeSet::new();
        for p in &t.predecessors{
            if !(-3650..=3650).contains(&p.lag_days)||p.predecessor==t.id||!seen.insert((p.predecessor,p.kind as u8)){return Err(format!("活动 {} 自关联、重复前置或滞后超出±3650日",t.name));}
            let i=*index.get(&p.predecessor).ok_or_else(||format!("{} 前置引用缺失",t.name))?;
            let di=i64::from(tasks[i].1);let dj=i64::from(*dj);let lag=i64::from(p.lag_days);
            let weight=match p.kind{ActivityDependencyKind::FS=>di+lag,ActivityDependencyKind::SS=>lag,ActivityDependencyKind::FF=>di-dj+lag,ActivityDependencyKind::SF=>-dj+lag};
            next[i].push((j,weight));inbound[j]+=1;
        }
    }
    for (i,c) in inbound.iter().enumerate(){if *c==0{queue.push_back(i);}}
    let mut order=vec![];let mut finish=0;
    while let Some(i)=queue.pop_front(){
        order.push(i);let (t,d)=&tasks[i];let end=start[i]+i64::from(*d);
        if end>i64::from(MAX_PLAN_DAY)||t.fixed_start_day.is_some_and(|v|start[i]!=i64::from(v)-1)||t.finish_by_day.is_some_and(|v|end>i64::from(v)){
            return Err(format!("{} 最早日期与固定开工/最迟完工/工期上限冲突",t.name));
        }
        finish=finish.max(end);
        for &(j,w) in &next[i]{start[j]=start[j].max(start[i]+w);inbound[j]-=1;if inbound[j]==0{queue.push_back(j);}}
    }
    if order.len()!=n{return Err("活动依赖存在循环；不计算伪关键路径".into());}
    let mut late:Vec<_>=tasks.iter().map(|(t,d)|{
        let mut l=finish-i64::from(*d);
        if let Some(v)=t.finish_by_day{l=l.min(i64::from(v)-i64::from(*d));}
        if let Some(v)=t.fixed_start_day{l=l.min(i64::from(v)-1);}
        l
    }).collect();
    for &i in order.iter().rev(){for &(j,w) in &next[i]{late[i]=late[i].min(late[j]-w);}}
    let mut rows=vec![];
    for (i,(t,d)) in tasks.iter().enumerate(){
        if late[i]<start[i]{return Err(format!("{} 负总时差，约束不可满足",t.name));}
        let ff=next[i].iter().map(|(j,w)|start[*j]-(start[i]+w)).min().unwrap_or(finish-start[i]-i64::from(*d));
        rows.push(ActivityTiming{id:t.id,duration_days:*d,early_start:(start[i]+1) as i32,early_finish:(start[i]+i64::from(*d)) as i32,late_start:(late[i]+1) as i32,late_finish:(late[i]+i64::from(*d)) as i32,total_float:(late[i]-start[i]) as i32,free_float:ff.min(late[i]-start[i]) as i32});
    }
    // Exclusive resource label is a single-capacity declaration, no resource leveling.
    // Reject overlapping integer-day execution, including simultaneous endpoints.
    for i in 0..n{for j in i+1..n{
        let resource=tasks[i].0.resource.trim();
        if !resource.is_empty()&&resource==tasks[j].0.resource.trim()&&rows[i].early_start<=rows[j].early_finish&&rows[j].early_start<=rows[i].early_finish{
            return Err(format!("独占资源 {} 冲突：{} D{}–{} 与 {} D{}–{}；调整依赖/限制，未自动平衡",resource,tasks[i].0.name,rows[i].early_start,rows[i].early_finish,tasks[j].0.name,rows[j].early_start,rows[j].early_finish));
        }
    }}
    Ok(rows)
}

#[cfg(test)]
mod tests{
    use super::*;
    use eng_bim::{ActivityDuration,ActivityDependency};
    fn t(name:&str,d:i32)->(ConstructionActivity,i32){
        (ConstructionActivity{id:Uuid::new_v4(),name:name.into(),phase:"".into(),entity_ids:vec![],duration:ActivityDuration::Manual{days:d},predecessors:vec![],not_before_day:1,fixed_start_day:None,finish_by_day:None,resource:"".into(),temporary:false},d)
    }
    fn dep(to:&mut(ConstructionActivity,i32),from:&(ConstructionActivity,i32),kind:ActivityDependencyKind,lag:i32){to.0.predecessors.push(ActivityDependency{predecessor:from.0.id,kind,lag_days:lag});}
    #[test]
    fn known_network_calendar_inclusive_float_and_generalized_types(){
        let a=t("A",4);let mut b=t("B",3);let mut c=t("C",2);let mut d=t("D",2);
        dep(&mut b,&a,ActivityDependencyKind::FS,0);dep(&mut c,&a,ActivityDependencyKind::SS,1);dep(&mut d,&b,ActivityDependencyKind::FS,1);dep(&mut d,&c,ActivityDependencyKind::FS,0);
        let rows=daily_cpm(&[a.clone(),b.clone(),c.clone(),d.clone()]).unwrap();
        assert_eq!(rows.iter().map(|r|(r.early_start,r.early_finish,r.total_float,r.free_float)).collect::<Vec<_>>(),vec![(1,4,0,0),(5,7,0,0),(2,3,5,5),(9,10,0,0)]);
        let mut x=t("FF",2);dep(&mut x,&a,ActivityDependencyKind::FF,0);
        let mut y=t("SF",2);dep(&mut y,&a,ActivityDependencyKind::SF,3);
        let rows=daily_cpm(&[a.clone(),x,y]).unwrap();assert_eq!((rows[1].early_start,rows[1].early_finish),(3,4));assert_eq!((rows[2].early_start,rows[2].early_finish),(2,3));
        b.0.fixed_start_day=Some(4);assert!(daily_cpm(&[a.clone(),b.clone()]).is_err());b.0.fixed_start_day=None;b.0.finish_by_day=Some(6);assert!(daily_cpm(&[a.clone(),b.clone()]).is_err());
        let mut lead=t("lead",2);dep(&mut lead,&a,ActivityDependencyKind::FS,-2);assert_eq!(daily_cpm(&[a.clone(),lead]).unwrap()[1].early_start,3);
        let mut cycle=a.clone();dep(&mut cycle,&b,ActivityDependencyKind::FS,0);assert!(daily_cpm(&[cycle,b]).is_err());
    }
    #[test]
    fn exclusive_resource_and_deadline_conflicts(){
        let(mut a,mut b)=(t("A",2),t("B",3));a.0.resource="crew".into();b.0.resource="crew".into();
        assert!(daily_cpm(&[a.clone(),b.clone()]).unwrap_err().contains("资源"));
        dep(&mut b,&a,ActivityDependencyKind::FS,0);let r=daily_cpm(&[a,b]).unwrap();assert_eq!(r[1].early_start,3);
    }
}
