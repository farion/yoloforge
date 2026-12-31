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
    for stage in [
        Stage::Releases,
        Stage::Integrations,
        Stage::MainDelivery,
        Stage::Merger,
        Stage::Supervisor,
        Stage::Scheduler,
    ] {
        if let Err(error) = step(stage) {
            failures.push(format!("{stage:?}: {error:?}"));
        }
    }
    failures
}

#[cfg(test)]
#[path = "../tests/unit/orchestration/tests.rs"]
mod tests;
