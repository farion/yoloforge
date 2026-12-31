package dev.yoloforge.mobile

internal const val UNARCHIVE_CAPABILITY = "chat-intent-unarchive-v1"

/** Transport actions; permissions always come from the generated state catalogue. */
internal enum class IntentAction(val code: String, val label: String, val help: String) {
    Requeue(
        "requeue",
        "Neu einreihen",
        "Der Intent wird erneut dem Orchestrator vorgelegt. Bisherige Sessions und Arbeitsstände bleiben erhalten.",
    ),
    Implement(
        "implement",
        "Jetzt implementieren",
        "Der Implementer erhält einen neuen Auftrag mit Vorrang, ohne erneute Orchestrierung. Bisherige Arbeitsstände bleiben erhalten.",
    ),
    Validate(
        "validate",
        "Jetzt validieren",
        "Der Reviewer prüft den gespeicherten Arbeitsstand erneut. Ein früheres Review wird dafür nicht übernommen.",
    ),
    Merge(
        "merge",
        "Jetzt mergen",
        "Deine Bestätigung ersetzt die Reviewer-Freigabe für diesen Git-Snapshot. Der Integrator übernimmt ihn erst nach erfolgreichen Git-Prüfungen.",
    ),
    Accept("accept", "Intent abnehmen", ""),
    Unarchive("unarchive", "Aus Archiv holen", ""),
    Archive("archive", "Intent archivieren", "");

    fun permittedBy(state: IntentState): Boolean =
        when (this) {
            Requeue -> state.permits("enqueue") || state.permits("reopen") || state.permits("retry")
            Implement ->
                state.permits("implement") || state.permits("retry") || state.permits("reopen")
            Validate -> state.permits("validate")
            Merge -> state.permits("approve")
            Accept -> state.permits("accept")
            Archive,
            Unarchive -> state.permits("reopen")
        }
}
