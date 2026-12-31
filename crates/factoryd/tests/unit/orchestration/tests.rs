use super::*;

#[test]
fn stateless_failed_integration_does_not_starve_handoffs_reviews_or_dispatch() {
    let mut visited = Vec::new();
    let errors = run(|stage| {
        visited.push(stage);
        if stage == Stage::Integrations {
            Err("duplicate candidate identity")
        } else {
            Ok(())
        }
    });
    assert_eq!(
        visited,
        vec![
            Stage::Releases,
            Stage::Integrations,
            Stage::MainDelivery,
            Stage::Merger,
            Stage::Supervisor,
            Stage::Scheduler
        ]
    );
    assert_eq!(
        errors,
        vec!["Integrations: \"duplicate candidate identity\""]
    );
}
