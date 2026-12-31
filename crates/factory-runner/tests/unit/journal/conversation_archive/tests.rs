use super::*;
use factory_core::RunnerId;

#[test]
fn purge_removes_only_the_selected_commands_committed_and_interrupted_captures() {
    let directory = tempfile::tempdir().unwrap();
    let journal = Journal::open(
        &directory.path().join("journal"),
        "http://localhost",
        RunnerId::new(),
    )
    .unwrap();
    let id = CommandId::new();
    let path = journal.conversation_archive_path(id);
    let captures = path.parent().unwrap();
    std::fs::create_dir_all(captures).unwrap();
    std::fs::write(&path, "committed").unwrap();
    let partial = captures.join(format!("{id}.interrupted"));
    let rollback = captures.join(format!("{id}.interrupted-journal"));
    let other = journal.conversation_archive_path(CommandId::new());
    for file in [&partial, &rollback, &other] {
        std::fs::write(file, "retained").unwrap();
    }
    journal.remove_conversation_archive(id).unwrap();
    assert!(!path.exists());
    assert!(!partial.exists());
    assert!(!rollback.exists());
    assert_eq!(std::fs::read_to_string(other).unwrap(), "retained");
    journal.remove_conversation_archive(id).unwrap();
}
