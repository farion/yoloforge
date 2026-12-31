use super::*;

#[test]
fn resource_samples_reject_invalid_numbers_but_allow_multiple_busy_cores() {
    let mut usage = ResourceUsage {
        workspace_error: None,
        captured_unix_ms: 1,
        host_cpu_percent: Some(50.0),
        host_memory_used_bytes: 10,
        host_memory_total_bytes: 20,
        logical_cpus: None,
        process_cpu_percent: Some(250.0),
        process_memory_bytes: 5,
        own_process_memory_bytes: Some(2),
    };
    assert!(usage.valid());
    usage.host_cpu_percent = Some(f32::NAN);
    assert!(!usage.valid());
    usage.host_cpu_percent = Some(101.0);
    assert!(!usage.valid());
    usage.host_cpu_percent = None;
    usage.process_cpu_percent = Some(-1.0);
    assert!(!usage.valid());
    usage.process_cpu_percent = None;
    assert!(usage.valid(), "The first sample has no CPU delta yet");
    usage.host_memory_used_bytes = 21;
    assert!(!usage.valid());
}

#[test]
fn own_memory_is_optional_for_old_peers_and_cannot_exceed_tree_memory() {
    let legacy = serde_json::json!({"captured_unix_ms":1,"host_cpu_percent":null,
        "host_memory_used_bytes":10,"host_memory_total_bytes":20,
        "process_cpu_percent":null,"process_memory_bytes":5});
    let mut usage: ResourceUsage = serde_json::from_value(legacy.clone()).unwrap();
    assert!(usage.own_process_memory_bytes.is_none());
    assert_eq!(serde_json::to_value(&usage).unwrap(), legacy);
    usage.own_process_memory_bytes = Some(6);
    assert!(!usage.valid());
    usage.own_process_memory_bytes = Some(5);
    assert!(usage.valid());
}
