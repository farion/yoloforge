use super::*;

#[test]
fn fallback_reports_exact_commit_pair_instead_of_guessing_a_pending_operation() {
    assert_eq!(
        description(
            "/checkout",
            wire::TargetPhase::Waiting,
            Some("local-commit"),
            Some("factory-commit"),
            123,
            true
        ),
        crate::tr!(
            "Lokaler Commit {} · Factory-Commit {}",
            "local-commit",
            "factory-commit"
        )
    );
    assert_eq!(
        description(
            "/checkout",
            wire::TargetPhase::Waiting,
            None,
            Some("factory-commit"),
            0,
            true
        ),
        crate::tr!("Keine Git-Meldung für {}", "/checkout")
    );
    assert_eq!(
        description(
            "/checkout",
            wire::TargetPhase::Waiting,
            None,
            Some("factory-commit"),
            123,
            true
        ),
        crate::tr!(
            "Factory-Commit {} · kein lokaler Commit für {} gemeldet",
            "factory-commit",
            "/checkout"
        )
    );
}

#[test]
fn active_git_report_names_known_checkout_but_offline_never_claims_processing() {
    assert_eq!(
        description(
            "/checkout",
            wire::TargetPhase::Syncing,
            None,
            None,
            123,
            true
        ),
        crate::tr!("Git-Abgleich für {}", "/checkout")
    );
    assert_eq!(
        description(
            "/checkout",
            wire::TargetPhase::Syncing,
            None,
            None,
            123,
            false
        ),
        crate::tr!("Offline")
    );
}
