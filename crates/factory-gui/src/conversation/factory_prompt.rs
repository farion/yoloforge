/// Describe the archived request, never infer execution progress from it.
pub(super) fn purpose<'a>(role: &str, text: &'a str) -> &'a str {
    match role {
        "merger"
            if text.contains("Resolve the Git conflict ")
                || text.contains("Resolve the integration conflict only.")
                || text.contains("Resolve the reviewed change against the target pin") =>
        {
            crate::tr!("Merge-Konflikte beheben und Ergebnis prüfen")
        }
        "merger" if text.contains("This is automatic maintenance, not a\nuser conversation.") => {
            crate::tr!("Fehlgeschlagene Projektprüfung reparieren")
        }
        "merger" => crate::tr!("Änderungen integrieren und prüfen"),
        "reviewer" => crate::tr!("Umsetzung prüfen und Review erstellen"),
        "supervisor" => crate::tr!("Session auswerten und nächsten Schritt bestimmen"),
        "memorizer" | "orchestrator-memory" => crate::tr!("Projektwissen aus der Session sichern"),
        "orchestrator-question" => crate::tr!("Rückfrage zum Intent vorbereiten"),
        "orchestrator" => crate::tr!("Intent einordnen und nächste Schritte planen"),
        _ => text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or(text),
    }
}
