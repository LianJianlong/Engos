//! Bounded continuous-time translation screening. Geometry is not solver dynamics.
//! Exact box classification is inherited from eng_constraints. All other shapes
//! are conservatively screened by their outer bounds; overlap is a candidate.
use super::*;

const US:i128=1_000_000;
// 100 nm band around the computed interval. Decimal uses 28 significant digits;
// source positions are bounded to 1e16 nm and fractions are dimensionless.
const BAND_NM:Decimal=dec!(100);
#[derive(Debug,Clone,serde::Serialize)]
pub(super) struct SweepFinding {
    pub a:Uuid,pub b:Uuid,pub a_name:String,pub b_name:String,
    pub status:&'static str,pub interval_basis:&'static str,pub active_task_a:Option<String>,pub active_task_b:Option<String>,
    pub segment_start_offset_seconds:Decimal,pub segment_end_offset_seconds:Decimal,pub start_offset_seconds:Decimal,pub end_offset_seconds:Decimal,
    pub witness_offset_seconds:Decimal,pub witness_box_overlap_m3:Decimal,
}
#[derive(Debug,Clone,serde::Serialize)]
pub(super) struct SweepScan {
    pub scope:&'static str,pub plan_start_second:i64,pub intervals:usize,pub pairs:usize,
    pub solid_box_pairs:usize,pub other_geometry_pairs:usize,pub confirmed:usize,pub candidates:usize,
    pub truncated:bool,pub findings:Vec<SweepFinding>,pub uncertainty_band_nm:Decimal,
}
impl SweepScan {pub fn needs_review(&self)->bool{self.confirmed>0||self.candidates>0||self.truncated}}
#[derive(Clone,Copy)]
struct Pose{start:[Decimal;3],end:[Decimal;3],constant:[Option<i128>;3]}
fn d(n:i128)->Decimal{Decimal::from_i128_with_scale(n,0)}
fn us(s:i64)->i128{i128::from(s)*US}
fn knot(t:&ImportedMotionTask,w:&MotionWaypoint)->i128{us(t.start_second)+i128::from(t.finish_second-t.start_second)*i128::from(w.progress_ppm)}
fn fixed(p:FixedPoint3D)->Pose{let n=point_nm(p);Pose{start:n.map(d),end:n.map(d),constant:n.map(Some)}}
// The open time segment contains no visibility, action or waypoint breakpoint.
// Sample at its midpoint to select the applicable continuous pose, then evaluate
// its two one-sided limits. Installation/removal jumps are not swept as motion.
fn segment_pose(e:&EngineeringEntity,actions:&[(&ImportedMotionAction,&ImportedMotionTask)],lo:i128,hi:i128)->Option<Pose>{
    if actions.is_empty(){return Some(fixed(e.origin));}
    let mid2=lo+hi;
    let mut p=matches!(actions[0].0.kind,ImportedMotionKind::RemoveAtFinish).then(||fixed(e.origin));
    for (a,t) in actions{
        if mid2<2*us(t.start_second){break;}
        match &a.kind{
            ImportedMotionKind::InstallAtFinish=>if mid2>=2*us(t.finish_second){p=Some(fixed(e.origin));},
            ImportedMotionKind::RemoveAtFinish=>if mid2>=2*us(t.finish_second){p=None;},
            ImportedMotionKind::TranslatePath{waypoints}=>{
                if mid2>=2*us(t.finish_second){p=Some(fixed(waypoints.last()?.origin));continue;}
                let w=waypoints.windows(2).find(|w|mid2>=2*knot(t,&w[0])&&mid2<2*knot(t,&w[1]))?;
                let t0=knot(t,&w[0]);let t1=knot(t,&w[1]);
                let n0=point_nm(w[0].origin);let n1=point_nm(w[1].origin);
                let at=|x:i128|{let f=d(x-t0)/d(t1-t0);std::array::from_fn(|i|d(n0[i])+d(n1[i]-n0[i])*f)};
                p=Some(Pose{start:at(lo),end:at(hi),constant:std::array::from_fn(|i|(n0[i]==n1[i]).then_some(n0[i]))});
            }
        }
    }
    p
}
fn dims(e:&EngineeringEntity)->[i128;3]{[e.dims.length.as_nm(),e.dims.width.as_nm(),e.dims.height.as_nm()]}
// Clip a common normalized interval to strict axis overlap. At exactly
// constant coordinates a real shared face is not a positive-volume clash.
fn clip(a:Pose,b:Pose,ad:[i128;3],bd:[i128;3],band:Decimal)->Option<(Decimal,Decimal)>{
    let(mut enter,mut exit)=(Decimal::ZERO,Decimal::ONE);
    for i in 0..3{
        let(low,high)=(-d(bd[i])-band,d(ad[i])+band);
        if low>=high{return None;}
        if let (Some(x),Some(y))=(a.constant[i],b.constant[i]){
            let r=d(y-x);
            // Exact known fixed-axis separation, including touching; no
            // numerical uncertainty needed here. Positive penetration below
            // the contracted band stays a candidate.
            if r<=-d(bd[i])||r>=d(ad[i]){return None;}
            if r<=low||r>=high{return None;}continue;
        }
        let r0=b.start[i]-a.start[i];let r1=b.end[i]-a.end[i];let v=r1-r0;
        if r0.max(r1)<=low||r0.min(r1)>=high{return None;}
        if v==Decimal::ZERO{continue;}
        // Do not divide tiny velocities unless a crossing lies inside [0,1].
        if r0<=low&&r1>low{enter=enter.max((low-r0)/v);}
        if r0>=high&&r1<high{enter=enter.max((high-r0)/v);}
        if r0<high&&r1>=high{exit=exit.min((high-r0)/v);}
        if r0>low&&r1<=low{exit=exit.min((low-r0)/v);}
        if enter>=exit{return None;}
    }
    (enter<exit).then_some((enter,exit))
}
fn box_volume(a:Pose,b:Pose,ad:[i128;3],bd:[i128;3],f:Decimal)->Decimal{
    // Convert axis penetration to metres before multiplication to avoid cubic
    // nanometre overflow. This is a witness estimate, never a maximum volume.
    (0..3).map(|i|{let x=a.start[i]+(a.end[i]-a.start[i])*f;let y=b.start[i]+(b.end[i]-b.start[i])*f;((x+d(ad[i])).min(y+d(bd[i]))-x.max(y)).max(Decimal::ZERO)/dec!(1000000000)}).product()
}
pub(super) fn run(s:&MotionScenario,es:&[EngineeringEntity])->Result<SweepScan,String>{
    verify(s,es)?;
    let(start,end)=bounds(s);let mut ticks=BTreeSet::from([us(start),us(end)]);
    let mut tracks=BTreeMap::<Uuid,Vec<(&ImportedMotionAction,&ImportedMotionTask)>>::new();
    for a in &s.actions{let t=task(s,&a.task_key)?;ticks.insert(us(t.start_second));ticks.insert(us(t.finish_second));if let ImportedMotionKind::TranslatePath{waypoints}=&a.kind{for w in waypoints{ticks.insert(knot(t,w));}}tracks.entry(a.target_id).or_default().push((a,t));}
    for track in tracks.values_mut(){track.sort_by_key(|(_,t)|(t.start_second,t.finish_second));}
    let ticks:Vec<_>=ticks.into_iter().collect();
    if ticks.len()>2048||ticks.len().saturating_mul(es.len().saturating_mul(es.len().saturating_sub(1))/2)>500_000{return Err("连续分段或实体配对超出本阶段预算".into());}
    let mut out=SweepScan{scope:"Piecewise linear translation; solid-box numeric penetration / other geometry conservative outer bounds; 100 nm uncertainty band; isolated instantaneous event boundaries in sampled evidence; not rotation, dynamics or professional safety certification",plan_start_second:start,intervals:0,pairs:0,solid_box_pairs:0,other_geometry_pairs:0,confirmed:0,candidates:0,truncated:false,findings:vec![],uncertainty_band_nm:BAND_NM};
    let solid:Vec<_>=es.iter().map(eng_constraints::is_plain_solid_box).collect();
    for seg in ticks.windows(2){let(lo,hi)=(seg[0],seg[1]);if hi<=lo{continue;}out.intervals+=1;
        let poses:Vec<_>=es.iter().map(|e|segment_pose(e,tracks.get(&e.id).map(Vec::as_slice).unwrap_or(&[]),lo,hi)).collect();
        for i in 0..es.len(){for j in i+1..es.len(){let(a,b)=(&es[i],&es[j]);if !tracks.contains_key(&a.id)&&!tracks.contains_key(&b.id){continue;}
            let(Some(ap),Some(bp))=(poses[i],poses[j])else{continue;};out.pairs+=1;
            let boxes=solid[i]&&solid[j];if boxes{out.solid_box_pairs+=1;}else{out.other_geometry_pairs+=1;}
            let(ad,bd)=(dims(a),dims(b));let Some(expanded)=clip(ap,bp,ad,bd,BAND_NM)else{continue;};
            let cert=if boxes{clip(ap,bp,ad,bd,-BAND_NM)}else{None};
            // Only confirmed interior when both solid boxes and contracted
            // interval positive; otherwise outer-bound/numeric candidate.
            let(conf,w)=if let Some(inner)=cert{out.confirmed+=1;(true,inner)}else{out.candidates+=1;(false,expanded)};
            let nominal_result=clip(ap,bp,ad,bd,Decimal::ZERO);let nominal=nominal_result.unwrap_or(expanded);
            let f=(w.0+w.1)/dec!(2);let offset=|q:Decimal|(d(lo-us(start))+d(hi-lo)*q)/dec!(1000000);
            let active=|id:Uuid|tracks.get(&id).and_then(|v|v.iter().find(|(_,t)|2*us(t.start_second)<=lo+hi&&lo+hi<2*us(t.finish_second))).map(|(_,t)|t.key.clone());
            if out.findings.len()<1000{out.findings.push(SweepFinding{a:a.id,b:b.id,a_name:a.name.clone(),b_name:b.name.clone(),status:if conf{"SOLID_BOX_PENETRATION"}else{"CONSERVATIVE_CANDIDATE"},interval_basis:if nominal_result.is_some(){"NOMINAL"}else{"EXPANDED_NUMERIC_BAND"},active_task_a:active(a.id),active_task_b:active(b.id),segment_start_offset_seconds:offset(Decimal::ZERO),segment_end_offset_seconds:offset(Decimal::ONE),start_offset_seconds:offset(nominal.0).round_dp(9),end_offset_seconds:offset(nominal.1).round_dp(9),witness_offset_seconds:offset(f).round_dp(9),witness_box_overlap_m3:box_volume(ap,bp,ad,bd,f).round_dp(12)});}else{out.truncated=true;}
        }}
    }
    Ok(out)
}

#[cfg(test)]
mod tests{
    use super::*;
    fn p(x:i128,y:i128)->FixedPoint3D{point_from([x,y,0])}
    fn linear(x0:i128,x1:i128,y:i128)->Pose{Pose{start:[d(x0),d(y),Decimal::ZERO],end:[d(x1),d(y),Decimal::ZERO],constant:[(x0==x1).then_some(x0),Some(y),Some(0)]}}
    #[test]
    fn r17o_sweep_numeric_band_and_exact_fixed_axis_touch(){
        let dim=[1_000_000_000;3];let a=linear(0,4_000_000_000,0);let b=linear(4_000_000_000,0,0);
        assert_eq!(clip(a,b,dim,dim,Decimal::ZERO),Some((dec!(0.375),dec!(0.625))));assert_eq!(box_volume(a,b,dim,dim,dec!(0.5)),Decimal::ONE);
        assert!(clip(a,linear(4_000_000_000,0,1_000_000_000),dim,dim,BAND_NM).is_none());
        let narrow=linear(4_000_000_000,0,999_999_950);assert!(clip(a,narrow,dim,dim,BAND_NM).is_some());assert!(clip(a,narrow,dim,dim,-BAND_NM).is_none());
        let away=linear(4_000_000_000,8_000_000_000,0);assert!(clip(a,away,dim,dim,BAND_NM).is_none());
    }
    #[test]
    fn r17o_fractional_knots_visibility_and_nonbox_candidate(){
        let mut a=super::super::tests::fixture();a.doc.entities.truncate(2);let mut es=a.doc.entities.clone();es[1].category=eng_bim::EntityCategory::MepEquipment;
        let task=ImportedMotionTask{key:"1".into(),code:"M".into(),name:"Move".into(),wbs:"".into(),start_second:100,finish_second:110};
        let plan=eng_bim::ImportedMotionPlan{id:Uuid::new_v4(),format:"test".into(),project_key:"test".into(),source_name:"test".into(),source_sha256:"a".repeat(64),date_basis:"test".into(),tasks:vec![task.clone()],ignored_summary_count:0};
        let action=ImportedMotionAction{id:Uuid::new_v4(),plan_id:plan.id,task_key:"1".into(),target_id:es[0].id,target_geometry_sha256:eng_bundle::model_geometry_sha256(&es[0]),kind:ImportedMotionKind::TranslatePath{waypoints:vec![MotionWaypoint{progress_ppm:0,origin:p(0,0)},MotionWaypoint{progress_ppm:333333,origin:p(1_333_332_000,0)},MotionWaypoint{progress_ppm:1_000_000,origin:p(4_000_000_000,0)}]}};
        let s=MotionScenario{import:plan,space:MotionSpace::Design,actions:vec![action.clone()],scene_sha256:scene_sha(&es),scene_members:vec![],rebind_review:None,plan_revision_review:None};
        let scan=run(&s,&es).unwrap();assert_eq!(scan.intervals,2);assert_eq!(scan.confirmed,0);assert_eq!(scan.candidates,2);assert_eq!(scan.findings[0].status,"CONSERVATIVE_CANDIDATE");
        let install=ImportedMotionAction{kind:ImportedMotionKind::InstallAtFinish,..action.clone()};let remove=ImportedMotionAction{kind:ImportedMotionKind::RemoveAtFinish,..action};
        assert!(segment_pose(&es[0],&[(&install,&task)],us(100),us(110)).is_none());assert!(segment_pose(&es[0],&[(&install,&task)],us(110),us(111)).is_some());
        assert!(segment_pose(&es[0],&[(&remove,&task)],us(100),us(110)).is_some());assert!(segment_pose(&es[0],&[(&remove,&task)],us(110),us(111)).is_none());
    }
}
