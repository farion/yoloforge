use super::*;
#[test]
fn navigation_process_followup_survives_an_idle_agent_and_only_parks_after_native_exit() {
    let now=Instant::now();
    let mut shells=vec![NativeShell {id:"sh_work".into(),status:"running".into(),..Default::default()}];
    assert_eq!(follow_deadline(&shells,false,now),Some(now+Duration::from_secs(2)));
    shells[0].status="exited".into();
    assert_eq!(follow_deadline(&shells,false,now),None);
    shells[0].output_size=200;
    assert_eq!(follow_deadline(&shells,false,now),Some(now),"Output pages drain without waiting for another agent event");
    shells[0].output_cursor=200;
    assert!(follow_deadline(&shells,true,now).is_some(),"Native input is delivered even after the parent settles");
}
#[test]
fn navigation_reuses_native_family_events_and_retries_only_after_a_real_wakeup_or_deadline() {
    let id=CommandId::new();let now=Instant::now();
    let mut family=Family {attempted:Some(id),next:Some(now+Duration::from_secs(8)),..Default::default()};
    assert!(!family.needs_refresh(id,"main",&BTreeSet::new(),now));
    assert!(family.needs_refresh(id,"main",&BTreeSet::new(),now+Duration::from_secs(8)));
    family.native.insert("child".into(),serde_json::json!({}));
    assert!(family.needs_refresh(id,"main",&BTreeSet::from(["child".into()]),now));
    assert!(!family.needs_refresh(id,"main",&BTreeSet::from(["another-main".into()]),now));
    assert!(family.needs_refresh(CommandId::new(),"main",&BTreeSet::new(),now),"A continuation is new work, not a second child");
}
