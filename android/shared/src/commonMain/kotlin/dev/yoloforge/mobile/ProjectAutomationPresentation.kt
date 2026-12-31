package dev.yoloforge.mobile

/** Labels for server-owned automation facts; log text never determines an outcome. */
object ProjectAutomationPresentation {
    fun blocker(code: String): String =
        when (code) {
            "" -> ""
            "server_upgrade" -> "Factory und App für den Integrator gemeinsam aktualisieren."
            "workspace_failed" -> "Der Integrator-Arbeitsbereich konnte nicht vorbereitet werden."
            "prompt_unconfirmed" ->
                "Der Prompt ist bisher weder im OpenCode-Verlauf noch in der Inbox sichtbar."
            "legacy_takeover_required",
            "worker_missing" ->
                "Die Factory wartet auf die Übernahme des bestehenden Integrators. Arbeitsstand und Verlauf bleiben erhalten."
            "model_missing" ->
                "Integrator-Modell oder Zugang nicht bereit. Prüfe Default-Modelle und Provider in den Desktop-Settings."
            "factory_state" -> "Prüfe zuerst den Factory-Stand unter Synchronisierung."
            "paused" -> "Projekt pausiert. Setze die Verarbeitung im Projektmenü fort."
            "busy" ->
                "Der Integrator wartet auf seinen Arbeitsbereich oder einen freien Merge-Slot."
            "agent_failed" ->
                "Die Factory setzt die Konfliktlösung nach einer kurzen Wartezeit automatisch fort. Arbeitsstand und Verlauf bleiben erhalten."
            "execution_idle" -> "OpenCode ist inaktiv. Die Factory wartet auf das Turn-Ergebnis."
            "opencode_unavailable" ->
                "Die Factory erreicht OpenCode nicht. Ein automatischer Wiederholungsversuch folgt."
            "archive_failed" ->
                "Der Integrator-Verlauf konnte nicht gespeichert werden. Prüfe Factory-Speicher und Log."
            "git_failed" ->
                "Git-Integration fehlgeschlagen. Prüfe Factory-Log und Git-Speicher. Ein automatischer Wiederholungsversuch folgt."
            "validation_failed" -> "Validierung fehlgeschlagen"
            else -> "Integrator meldet: $code"
        }

    fun handoff(reason: String): String =
        when (reason) {
            "release_failed" -> "Factory → Integrator: Fehlgeschlagenes Release untersuchen."
            "engineer_release" -> "Projekt-Engineer → Factory: Release-Skript ausführen."
            "script_changes" -> "Projekt-Engineer → Factory: Skriptänderungen integrieren."
            "script_conflict" ->
                "Project Engineer → Integrator: Konflikt beim Integrieren der Skriptänderungen auflösen."
            "validation_retry" ->
                "Projekt-Engineer → Factory: Validierung nach der Diagnose erneut ausführen."
            "product_repair",
            "validation_failed" -> "Factory → Integrator: Fehlgeschlagene Validierung reparieren."
            else -> reason
        }

    fun status(state: String): String =
        when (state) {
            "queued" -> "Wartet auf Runner"
            "running" -> "In Ausführung"
            "succeeded" -> "Erfolgreich"
            "interrupted" -> "Unterbrochen"
            "failed",
            "script_error" -> "Fehlgeschlagen"
            else -> state
        }

    fun nativeScriptStatus(state: String): String =
        when (state) {
            "running",
            "streaming" -> status("running")
            "pending" -> "Noch nicht gestartet"
            "completed",
            "success" -> status("succeeded")
            "failed",
            "error" -> status("failed")
            else -> state
        }

    fun action(action: String): String =
        when (action) {
            "waiting_runner" -> "Wartet auf geeigneten Projekt-Runner"
            "running" -> "Validierung läuft"
            "validated" -> "Validierung erfolgreich"
            "rechecked" -> "Durch neueren Validierungslauf ersetzt"
            "integrated_without_retry" -> "Ohne erneute Validierung in den Factory-Stand übernommen"
            "automatic_repair" ->
                "Die Factory leitet die automatische Reparatur nach dem Abbruch ein."
            "repair_product",
            "repair_scripts" -> "Integrator repariert die fehlgeschlagene Validierung"
            "repair_integration" -> "Integrator integriert die Skriptreparatur"
            "runner_reconnect" -> "Runner-Verbindung während der Validierung unterbrochen"
            "validation_failed" -> "Validierung fehlgeschlagen"
            "diagnosing" -> "Wartet auf den Integrator"
            else -> action
        }

    fun color(state: String): Int =
        when (state) {
            "succeeded" -> FactoryColors.GREEN
            "failed",
            "script_error" -> FactoryColors.RED
            "running" -> FactoryColors.BLUE
            else -> FactoryColors.AMBER
        }

    fun validationTitle(intentKey: String, integration: Long): String =
        if (intentKey.isEmpty()) "Integration #$integration validieren"
        else "$intentKey für die Integration validieren"

    fun validationDetails(
        commit: String,
        runner: String,
        elapsedMs: Long?,
        exitCode: Int?,
        nextAction: String,
        log: String,
    ): String = buildString {
        appendLine("$ bash .factory/validate.sh")
        appendLine("Commit: $commit")
        appendLine("Runner: $runner")
        append(elapsedMs?.let { "$it ms" } ?: "Laufend oder wartend")
        append(" · Exit: ").appendLine(exitCode?.toString() ?: "—")
        appendLine(action(nextAction))
        appendLine()
        append(log)
    }
}
