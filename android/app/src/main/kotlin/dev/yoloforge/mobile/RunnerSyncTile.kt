package dev.yoloforge.mobile

import org.json.JSONObject

internal fun gitReportTime(report: JSONObject) =
    report
        .optLong("seen_ms")
        .takeIf { it > 0 }
        ?.let { "Letzte Git-Meldung: ${IntentHistoryProjection.time(it)}" }

internal fun syncConfirmations(
    head: String,
    copies: List<SyncTile>,
    runners: Collection<SyncTile>,
): String? {
    val targets = copies + runners
    val confirmed = targets.count { it.status == ProjectSync.Status.CURRENT && it.commit == head }
    return if (head.isNotEmpty() && confirmed < targets.size)
        "Factory-Stand bestätigt: $confirmed von ${targets.size} Zielen"
    else null
}

/** Join the checkout receipt to its Runner tile, retaining both sets of actions. */
internal fun runnerCheckoutTile(
    base: SyncTile?,
    checkout: JSONObject,
    connected: Boolean,
    distance: String,
    integrate: SyncAction?,
    hasHead: Boolean = true,
): SyncTile {
    val error = IntentFlow.field(checkout, "error")
    val pending = IntentFlow.field(checkout, "request").isNotEmpty()
    val status = ProjectSync.checkoutStatus(base?.status, checkout, connected)
    val waitReason =
        when {
            error.isNotEmpty() -> null
            pending && IntentFlow.field(checkout, "phase") != "syncing" ->
                if (connected) "Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners."
                else "Übernahme eingereiht; startet nach Wiederverbindung des Runners."
            IntentFlow.field(checkout, "phase") == "waiting" && !hasHead ->
                "Wartet auf den ersten Factory-Referenzstand."
            IntentFlow.field(checkout, "phase") == "waiting" ->
                if (IntentFlow.field(checkout, "commit").isNotEmpty())
                    "Warte auf Bestätigung des Commits durch die Factory."
                else "Warte auf Git-Rückmeldung des Runners."
            else -> null
        }
    return SyncTile(
        base?.title ?: checkout.optString("name", "Runner"),
        listOfNotNull(base?.subtitle, IntentFlow.field(checkout, "path")).joinToString(" · "),
        status,
        IntentFlow.field(checkout, "commit").ifEmpty { base?.commit.orEmpty() },
        if (connected) distance else "",
        status.runnerLabel(),
        messages =
            if (!connected) emptyList()
            else
                (base?.messages.orEmpty() +
                    if (error.isNotEmpty()) listOf(error) else emptyList()) +
                    listOfNotNull(
                        waitReason,
                        if (
                            status in
                                listOf(
                                    ProjectSync.Status.RUNNING,
                                    ProjectSync.Status.CHECKOUT_WAITING,
                                    ProjectSync.Status.QUEUED,
                                )
                        )
                            gitReportTime(checkout)
                        else null,
                    ),
        messageColor =
            if (error.isNotEmpty()) FactoryStyle.RED else base?.messageColor ?: FactoryStyle.MUTED,
        open = base?.open,
        action = if (connected) base?.action else null,
        secondaryAction =
            if (connected && runnerCheckoutTakeoverAvailable(checkout)) integrate else null,
        autoSubmitAtMs =
            if (
                !connected ||
                    pending ||
                    IntentFlow.field(checkout, "phase") != "local_changes" ||
                    checkout.isNull("auto_submit_at_ms")
            )
                null
            else checkout.optLong("auto_submit_at_ms"),
    )
}

internal fun runnerCheckoutTakeoverAvailable(checkout: JSONObject) =
    IntentFlow.field(checkout, "request").isEmpty() &&
        IntentFlow.field(checkout, "phase") in listOf("local_changes", "unavailable")

internal fun runnerCheckoutTakeoverLabel(checkout: JSONObject) =
    when {
        IntentFlow.field(checkout, "phase") == "unavailable" -> "Übernahme erneut versuchen"
        !checkout.isNull("auto_submit_at_ms") -> "Jetzt direkt übernehmen"
        else -> "Lokale Änderungen einreichen"
    }
