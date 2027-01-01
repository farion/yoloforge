use super::*;

#[test]
fn stateless_parallel_siblings_and_join_pin_the_current_integrated_head() {
    let project = ProjectId::new();
    let first = "a".repeat(40);
    let latest = "b".repeat(40);
    assert_eq!(preparation_base(project, []).unwrap(), None);
    let sibling = (project, true, Some(first.clone()));
    assert_eq!(
        preparation_base(project, [sibling.clone()]).unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        preparation_base(project, [sibling.clone()]).unwrap(),
        Some(first.clone())
    );
    let waiting = (project, false, Some(first));
    assert!(preparation_base(project, [sibling.clone(), waiting]).is_err());
    let complete = (project, true, Some(latest.clone()));
    assert!(preparation_base(project, [sibling, complete.clone()]).is_err());
    // Rebuild solely from the persisted facts after the next integration.
    assert_eq!(
        preparation_base(project, [complete.clone(), complete]).unwrap(),
        Some(latest)
    );
}

#[test]
fn stateless_no_fallback_to_local_workspace_for_missing_or_foreign_dependency_base() {
    let project = ProjectId::new();
    assert!(preparation_base(project, [(project, true, None)]).is_err());
    assert!(preparation_base(project, [(project, true, Some("main".into()))]).is_err());
    assert!(preparation_base(project, [(ProjectId::new(), true, Some("a".repeat(40)))]).is_err());
    assert!(check_closure(true, false).is_err());
    assert!(check_closure(false, true).is_err());
    assert!(check_closure(false, false).is_ok());
}
