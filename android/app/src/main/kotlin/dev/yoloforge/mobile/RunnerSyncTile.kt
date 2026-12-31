package dev.yoloforge.mobile

import org.json.JSONObject

internal fun gitReportTime(report: JSONObject) =
    report
        .optLong("seen_ms")
        .takeIf { it > 0 }
        ?.let { "Letzte Git-Meldung: ${IntentHistoryProjection.time(it)}" }

internal fun JSONObject.checkoutReport() =
    CheckoutReport(
        IntentFlow.field(this, "phase"),
        IntentFlow.field(this, "error"),
        IntentFlow.field(this, "request").isNotEmpty(),
        if (isNull("auto_submit_at_ms")) null else optLong("auto_submit_at_ms"),
    )

/** Join the checkout receipt to its Runner tile, retaining both sets of actions. */
internal fun runnerCheckoutTile(
    base: SyncTile?,
    checkout: JSONObject,
    connected: Boolean,
    distance: String,
    integrate: SyncAction?,
    hasHead: Boolean = true,
): SyncTile {
    val report = checkout.checkoutReport()
    val error = report.error
    val status = report.status(base?.status, connected)
    val waitReason =
        when {
            error.isNotEmpty() -> null
            report.pending && report.phase != "syncing" ->
                if (connected) "Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners."
                else "Übernahme eingereiht; startet nach Wiederverbindung des Runners."
            report.phase == "waiting" && !hasHead -> "Wartet auf den ersten Factory-Referenzstand."
            report.phase == "waiting" ->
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
                                    SyncStatus.RUNNING,
                                    SyncStatus.CHECKOUT_WAITING,
                                    SyncStatus.QUEUED,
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
            report.autoSubmitAtMs?.takeIf {
                connected && !report.pending && report.phase == "local_changes"
            },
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
