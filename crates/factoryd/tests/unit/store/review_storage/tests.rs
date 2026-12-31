use super::*;

#[test]
fn stateless_review_primary_reads_select_only_typed_columns_and_constrained_variants() {
    for columns in [JOB_COLUMNS, HOSTED_COLUMNS] {
        for forbidden in ["json", "data", "*"] {
            assert!(!columns.contains(forbidden));
        }
    }
    let schema = include_str!("../../../../postgres/current/runtime_records.sql");
    assert!(schema.contains("kind='review'"));
    assert!(schema.contains("kind='integrate'"));
    assert!(schema.contains("review_command IS NULL AND candidate_commit IS NULL"));
    assert!(schema.contains("checkpoint_bytes IS NULL AND test_command IS NULL"));
    assert!(!schema.contains("json"));
    assert!(!schema.contains("payload"));
}

// Compile-only without explicit database test permission.
