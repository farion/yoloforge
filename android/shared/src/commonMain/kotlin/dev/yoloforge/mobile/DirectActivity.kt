package dev.yoloforge.mobile

data class DirectActivity(val label: String, val working: Boolean, val failed: Boolean = false) {

    fun color(): Int {
        return if (failed) FactoryColors.RED
        else if (working) FactoryColors.BLUE
        else if (label.startsWith("Wartet auf ")) FactoryColors.AMBER
        else
            when (label) {
                "Eingabe nötig",
                "Deine Antwort erforderlich",
                "Freigabe erforderlich",
                "Bereit" -> FactoryColors.PURPLE
                "Neuer Chat" -> FactoryColors.MUTED
                "Projekt pausiert" -> FactoryColors.AMBER
                "Prompt wartet auf den aktuellen Turn",
                "In Warteschlange" -> FactoryColors.AMBER
                "Keine Verbindung zur Factory.",
                "Warte auf Runner-Verbindung …" -> FactoryColors.AMBER
                "Fertig" -> FactoryColors.GREEN
                else -> pillColor(label)
            }
    }
}

fun acceptedPromptActivity(current: DirectActivity, awaitingExecution: Boolean): DirectActivity =
    if (awaitingExecution && current.label == "Fertig")
        DirectActivity("Antwort wird vorbereitet …", true)
    else current

fun directStartupLabel(summary: String): String? {
    if (!summary.startsWith("direct-start:")) {
        if (summary.startsWith("Wartet auf MCP: "))
            return "Warte auf MCP: " + summary.substring("Wartet auf MCP: ".length)
        return if (TextPolicy.blank(summary)) null else summary
    }
    val step = summary.removePrefix("direct-start:")
    val detail = step.substringAfter(':', "")
    return when (step.substringBefore(':')) {
        "clone" -> "Klone Repository"
        "fetch" -> "Aktualisiere Git-Stand"
        "init_repository" -> "Initialisiere Repository"
        "worktree" -> "Lege Worktree an"
        "harness" -> "Richte OpenCode-Konfiguration ein"
        "runner" -> "Warte auf Runner"
        "opencode" -> "Prüfe OpenCode"
        "opencode_retry" -> "OpenCode nicht erreichbar – erneuter Versuch"
        "session" -> "Erstelle Session"
        "mcp" -> "Verbinde MCP: " + detail
        "mcp_wait" -> "Warte auf MCP: " + detail
        "send" -> "Sende Prompt an OpenCode"
        else -> summary
    }
}

private fun retryActivity(detail: String) =
    DirectActivity("Automatischer Wiederholungsversuch: $detail", false, true)

fun queuedActivity(
    wait: String,
    detail: String,
    preparationFailed: Boolean,
    current: String?,
    currentDetail: String,
    input: () -> DirectActivity,
): DirectActivity? =
    when {
        wait == "publication" -> DirectActivity("Wartet auf Git-Übernahme", false)
        wait == "current_turn" && current != null ->
            currentTurnBlocker(current, currentDetail, input)
                ?: DirectActivity("Antwort wird vorbereitet …", true)
        preparationFailed -> DirectActivity("Fehlgeschlagen", false, true)
        wait == "paused" -> DirectActivity("Projekt pausiert", false)
        wait == "admission" || wait == "current_turn" ->
            DirectActivity("Antwort wird vorbereitet …", true)
        wait == "retry" -> retryActivity(detail)
        else -> null
    }

// These states belong to the current turn even when a follow-up is queued.
private fun currentTurnBlocker(
    kind: String,
    detail: String,
    input: () -> DirectActivity,
): DirectActivity? =
    when (kind) {
        "needs_input" -> input()
        "retry" -> retryActivity(detail)
        "finalizing" -> DirectActivity("Antwort entsteht …", true)
        "recovering" -> DirectActivity("Session wird wiederhergestellt", true)
        else -> null
    }

fun interactiveActivity(
    kind: String,
    detail: String,
    input: () -> DirectActivity,
): DirectActivity? {
    return when (kind) {
        "preparing",
        "delivering",
        "waiting_turn" -> DirectActivity("Antwort wird vorbereitet …", true)
        "working" -> DirectActivity("Antwort entsteht …", true)
        "paused" -> DirectActivity("Projekt pausiert", false)
        "failed" -> DirectActivity("Fehlgeschlagen", false, true)
        "idle" -> DirectActivity("Fertig", false)
        else -> currentTurnBlocker(kind, detail, input)
    }
}
