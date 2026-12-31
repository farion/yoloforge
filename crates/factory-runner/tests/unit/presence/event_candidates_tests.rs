use super::*;

#[test]
fn local_health_ticks_do_not_reload_unchanged_factory_history() {
    let (_sender, changes) = tokio::sync::watch::channel(Some(7));
    let mut candidates = Candidates {
        changes,
        observed: None,
        commands: None,
    };
    assert!(candidates.needs_read(Some(7)));
    candidates.commands = Some(vec![]);
    candidates.observed = Some(7);
    for _ in 0..100 {
        assert!(!candidates.needs_read(Some(7)));
    }
    assert!(candidates.needs_read(Some(8)));
    assert!(
        candidates.needs_read(None),
        "Older factories retain their existing reconciliation"
    );
}

#[tokio::test]
async fn a_command_revision_wakes_presence_without_waiting_for_the_health_tick() {
    let (sender, changes) = tokio::sync::watch::channel(Some(7));
    let mut candidates = Candidates {
        changes,
        observed: Some(7),
        commands: Some(vec![]),
    };
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), candidates.changed())
            .await
            .is_err()
    );
    sender.send_replace(Some(8));
    tokio::time::timeout(std::time::Duration::from_millis(20), candidates.changed())
        .await
        .unwrap();
    assert!(candidates.needs_read(*candidates.changes.borrow()));
}
