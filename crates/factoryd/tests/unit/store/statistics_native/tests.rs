use super::*;
#[test]
fn stateless_final_paths_use_the_immutable_publication_not_later_intent_continuations() {
    assert_eq!(final_boundary(Some(100),None),100);
    assert_eq!(final_boundary(None,Some(100)),100,"Legacy migration reuses its retained event boundary");
    assert_eq!(final_boundary(Some(200),Some(100)),100,"A replay cannot expand the old publication");
    assert_eq!(final_boundary(Some(u64::MAX),None),i64::MAX as u64);
    assert!(SNAPSHOT_PATHS.contains("f.at_ms<=$3"));
    assert!(SNAPSHOT_PATHS.find("f.at_ms<=$3").unwrap()<SNAPSHOT_PATHS.find("LIMIT 64").unwrap(),
        "Filter before paging so excluded later paths do not truncate the original page");
    assert!(SNAPSHOT_PATHS.contains("COALESCE(e.kind,'')<>'intent.final'"));
    let route=include_str!("../../../../src/archive_routes.rs");
    let handler=route.split("pub(super) async fn statistics_paths").nth(1).unwrap().split("#[derive").next().unwrap();
    assert!(handler.contains("runner_queue::receive("));
    assert!(handler.contains("|page:&factory_protocol::statistics::NativeStatisticsPaths|page.ready"),
        "Projection completion must resume the existing SSE receive, not park an incomplete finalization");
}
#[test]
fn stateless_statistics_measurements_validate_presence_binary_counts_and_compact_identities() {
    let before=FileState::from_bytes(b"");
    let after=FileState::from_bytes(b"added\n");
    let valid=FileMeasurement {path:"src/a.rs".into(),before_hash:before.identity(false),after_hash:after.identity(true),
        before_exists:false,after_exists:true,complete:true,binary:false,added:1,removed:0};
    assert!(measurement_valid(&valid));
    let mut invalid=valid.clone();
    invalid.before_exists=true;
    assert!(!measurement_valid(&invalid));
    invalid=valid.clone();invalid.binary=true;
    assert!(!measurement_valid(&invalid));
    invalid=valid.clone();invalid.complete=false;
    assert!(!measurement_valid(&invalid));
    invalid=valid.clone();invalid.path="../outside".into();
    assert!(!measurement_valid(&invalid));
    invalid=valid.clone();invalid.before_hash=format!("0:{}","1".repeat(64));
    assert!(!measurement_valid(&invalid));
}
#[test]
fn stateless_statistics_native_sources_have_relational_ownership_and_bounded_archive_invalidation() {
    let schema=include_str!("../../../../postgres/current/statistics.sql");
    assert_eq!(schema.matches("FOREIGN KEY(command_id,session_id) REFERENCES statistics_native_sessions").count(),2);
    assert!(schema.contains("UNIQUE(session_id,sequence,kind,origin,part)"));
    assert!(schema.contains("CHECK(before_exists OR octet_length(before_content)=0)"));
    let source=include_str!("../../../../src/store/statistics_native.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("event.files.len()).sum::<usize>()>256"));
    assert!(source.contains("m.message_id=$3"));
    assert!(source.contains("LIMIT 1) owner"));
    assert!(source.contains("WHERE session_id=$1 AND command_id=$2"));
    assert!(source.contains("observed_open_interval("));
    assert!(!source.contains("end:now"));
}
