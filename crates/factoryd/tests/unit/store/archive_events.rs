use super::*;

#[test]
fn stateless_runner_archive_batches_advance_without_skipping_large_messages() {
    let mib=1024*1024;
    assert_eq!(archive_prefix(std::iter::empty()),0);
    assert_eq!(archive_prefix(std::iter::repeat(100)),128);
    let mut remaining=&[mib/2,mib/2,1,2*mib,20,30][..];
    for expected in [2,1,1,2] {
        let n=archive_prefix(remaining.iter().copied());
        assert_eq!(n,expected);
        remaining=&remaining[n..];
    }
    assert!(remaining.is_empty());
}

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
