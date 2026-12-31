package dev.yoloforge.mobile

private val inactiveLabels =
    setOf(
        "Entwurf",
        "Abgebrochen",
        "Archiv",
        "Archiviert",
        "Geschlossen",
        "Session geschlossen",
        "Runtime beendet",
    )

private val intentByLabel = buildMap {
    for (state in IntentState.entries) {
        if (state.de !in this) put(state.de, state)
        if (state.en !in this) put(state.en, state)
    }
}

fun intentPillColor(state: IntentState): Int {
    return when (state.pillStatus()) {
        "ready" -> FactoryColors.GREEN
        "working" -> FactoryColors.BLUE
        "technical" -> if (state.waitYellowAfterMs < 0) FactoryColors.BLUE else FactoryColors.AMBER
        "user" -> FactoryColors.PURPLE
        "error" -> FactoryColors.RED
        "inactive" -> FactoryColors.MUTED
        else -> error("Unsupported pill status: ${state.pillStatus()}")
    }
}

fun pillColor(status: String): Int {
    intentByLabel[status]?.let {
        return intentPillColor(it)
    }
    val value = status.lowercase()
    if (
        value.contains("offline") ||
            value.contains("deaktiviert") ||
            value.contains("pausiert") ||
            status in inactiveLabels
    )
        return FactoryColors.MUTED
    if (
        value.contains("fehlgeschlagen") ||
            value.contains("blockiert") ||
            value.contains("abgelehnt")
    )
        return FactoryColors.RED
    if (
        value.contains("wartet auf opencode") ||
            value.contains("antwort gespeichert") ||
            value.contains("wiederholung") ||
            value.contains("eingereiht") ||
            value.contains("wartet auf runner") ||
            value.contains("wartet auf session") ||
            value.contains("wartet auf start") ||
            value.contains("orchestrator wartet") ||
            value.contains("wartet auf laufzeit") ||
            value.contains("wartet auf ausführungsumgebung") ||
            value.contains("warte auf") ||
            value == "wartend"
    )
        return FactoryColors.AMBER
    if (
        value.contains("antwort") ||
            value.contains("entscheidung") ||
            value.contains("abnahme") ||
            value.contains("eingabe") ||
            value.contains("einreichen") ||
            value == "offen"
    )
        return FactoryColors.PURPLE
    return when (status) {
        "Abgeschlossen",
        "Fertig",
        "Beantwortet",
        "Bereit",
        "Synchron",
        "Verbunden" -> FactoryColors.GREEN
        else -> FactoryColors.BLUE
    }
}
