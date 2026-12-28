use super::*;

#[test]
fn stateless_subagent_completion_notifies_once_and_unchanged_replays_do_not() {
    for _ in 0..100 {assert!(visible_subagent_change(false,false,true));}
    assert!(visible_subagent_change(false,true,false),"An empty completed child is visible too");
    for _ in 0..100 {assert!(!visible_subagent_change(true,true,false));}
    assert!(visible_subagent_change(true,true,true),"Revised completed history refreshes an open window");
    assert!(visible_subagent_change(true,false,true),"Already-visible history remains visible while revised pages arrive");
}

#[test]
fn stateless_subagent_archive_notifications_use_the_committed_history_transport() {
    let source=include_str!("../../../src/store/archive.rs");
    let report=source.split("pub fn report_subagent(").nth(1).unwrap()
        .split("pub fn subagents(").next().unwrap();
    let event=report.find("event(&tx,\"archive.subagents\"").unwrap();
    let commit=report.find("tx.commit()?").unwrap();
    assert!(event<commit,"Rollback must discard the archive notification");
    let variants=include_str!("../../../src/store/event_replay/variants.rs");
    let arm=variants.lines().find(|line|line.contains("\"archive.subagents\"")).unwrap();
    assert!(arm.split_once("=>").unwrap().0.split('|')
        .any(|kind|kind.trim()=="\"archive.subagents\""));
    assert_eq!(arm.split_once("=>").unwrap().1.trim(), "&[\"Revision\"],");
}
