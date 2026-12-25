#[test]
fn stateless_project_validation_is_independent_of_checkout_placement_and_intent_capacity() {
    assert!(CLAIM_CHECK.contains("i.resolution_oid=v.commit_oid"));
    assert!(CLAIM_CHECK.contains("NOT p.paused"));
    assert!(CLAIM_CHECK.contains("FOR UPDATE OF v SKIP LOCKED"));
    for dependency in ["project_runner_bindings", "project_mirrors", "scheduler_policies",
        "streams", "commands", "execution_command"] {
        assert!(!CLAIM_CHECK.contains(dependency), "{dependency}");
    }
    assert!(!CLAIM_CHECK.contains("project_releases"));
    for retired in ["mapping_kind", "mapping_runner", "runner_mapping", "project_sync_ready"] {
        assert!(!CLAIM_CHECK.contains(retired));
    }
    let migration = include_str!("../../../../../postgres/129_retire_project_runner_mapping.sql");
    assert!(migration.contains("CHECK (mapping_kind IS NOT DISTINCT FROM 'automatic' AND mapping_runner IS NULL)"));
    assert!(migration.contains("r.runner_id=p.mapping_runner"));
    for independent in ["DELETE FROM directs", "UPDATE directs", "DELETE FROM project_runner_bindings",
        "DELETE FROM project_mirrors", "UPDATE tickets", "DELETE FROM commands"] {
        assert!(!migration.contains(independent));
    }
}
