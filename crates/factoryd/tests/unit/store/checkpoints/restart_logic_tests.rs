use super::*;

#[test]
fn stateless_snapshot_bundles_reference_the_shared_command_owner() {
    let migration = include_str!("../../../../postgres/current/runtime_records.sql");
    assert!(migration.contains("CREATE TABLE checkpoint_bundles("));
    assert!(migration.contains("REFERENCES commands(id)"));
    assert!(!migration.contains("REFERENCES checkpoints(command_id)"));
    assert!(!migration.contains("DELETE FROM"));
}

#[test]
fn stateless_only_a_new_boot_on_the_same_machine_fences_the_original_execution() {
    let original = NativeRunnerBoot {
        machine: "a".repeat(64),
        boot: "1".repeat(64),
    };
    let rebooted = NativeRunnerBoot {
        machine: original.machine.clone(),
        boot: "2".repeat(64),
    };
    let other_host = NativeRunnerBoot {
        machine: "b".repeat(64),
        boot: rebooted.boot.clone(),
    };
    for (before, after, expected) in [
        (None, None, false),
        (Some(&original), None, false),
        (None, Some(&rebooted), false),
        (Some(&original), Some(&original), false),
        (Some(&original), Some(&other_host), false),
        (Some(&original), Some(&rebooted), true),
    ] {
        assert_eq!(native_boot_replaced(before, after), expected);
    }
}
