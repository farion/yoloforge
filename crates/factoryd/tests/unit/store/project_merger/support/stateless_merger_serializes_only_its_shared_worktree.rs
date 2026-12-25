#[test]
fn stateless_merger_serializes_only_its_shared_worktree() {
    assert!(MERGER_WORKTREE_BUSY.contains("c.id=m.command_id"));
    for unrelated in ["command_agents", "role", "streams", "processing_token"] {
        assert!(!MERGER_WORKTREE_BUSY.contains(unrelated), "{unrelated}");
    }
}
