//! Describe only reported Git facts; a missing operation is never guessed.
use super::*;

pub(super) fn description(
    path: &str,
    phase: wire::TargetPhase,
    commit: Option<&str>,
    head: Option<&str>,
    seen_ms: u64,
    connected: bool,
) -> String {
    if !connected {
        return crate::tr!("Offline").into();
    }
    match phase {
        wire::TargetPhase::Syncing => return crate::tr!("Git-Abgleich für {}", path),
        wire::TargetPhase::LocalChanges => return crate::tr!("Lokale Änderungen in {}", path),
        wire::TargetPhase::Unavailable => {
            return crate::tr!("Arbeitskopie nicht verfügbar: {}", path)
        }
        _ => {}
    }
    match (commit, head) {
        (Some(local), Some(factory)) if local == factory => {
            crate::tr!("Commit {} lokal und bei der Factory", local)
        }
        (Some(local), Some(factory)) => {
            crate::tr!("Lokaler Commit {} · Factory-Commit {}", local, factory)
        }
        (Some(local), None) => {
            crate::tr!("Lokaler Commit {} · kein Factory-Commit gemeldet", local)
        }
        (None, _) if seen_ms == 0 => crate::tr!("Keine Git-Meldung für {}", path),
        (None, Some(factory)) => {
            crate::tr!(
                "Factory-Commit {} · kein lokaler Commit für {} gemeldet",
                factory,
                path
            )
        }
        (None, None) => crate::tr!("Kein Commit für {} gemeldet", path),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/project_sync_view/evidence_tests.rs"]
mod tests;
