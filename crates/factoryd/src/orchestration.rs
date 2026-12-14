//! Independently committed orchestration stages. One broken integration must
//! not prevent review processing, supervision or dispatch of unrelated work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Releases,
    Integrations,
    MainDelivery,
    Merger,
    Supervisor,
    Scheduler,
}

pub fn run<E: std::fmt::Debug>(mut step: impl FnMut(Stage) -> Result<(), E>) -> Vec<String> {
    let mut failures = Vec::new();
    for stage in [Stage::Releases, Stage::Integrations, Stage::MainDelivery,
        Stage::Merger, Stage::Supervisor, Stage::Scheduler] {
        if let Err(error) = step(stage) {
            failures.push(format!("{stage:?}: {error:?}"));
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_failed_integration_does_not_starve_handoffs_reviews_or_dispatch() {
        let mut visited = Vec::new();
        let errors = run(|stage| {
            visited.push(stage);
            if stage == Stage::Integrations { Err("duplicate candidate identity") } else { Ok(()) }
        });
        assert_eq!(visited, vec![Stage::Releases, Stage::Integrations, Stage::MainDelivery,
            Stage::Merger, Stage::Supervisor, Stage::Scheduler]);
        assert_eq!(errors, vec!["Integrations: \"duplicate candidate identity\""]);
    }
}
