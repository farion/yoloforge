package dev.yoloforge.mobile

import org.json.JSONObject

internal fun gitReportTime(report: JSONObject) =
    report
        .optLong("seen_ms")
        .takeIf { it > 0 }
        ?.let { "Letzte Git-Meldung: ${IntentHistoryProjection.time(it)}" }

internal fun offlineGitMessages(report: JSONObject): List<String> = buildList {
    gitReportTime(report)?.let { add(it) }
    IntentFlow.field(report, "error")
        .takeIf { it.isNotEmpty() }
        ?.let { add("Zuletzt gemeldeter Git-Fehler: $it") }
}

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
    factoryHead: String = "",
): SyncTile {
    val report = checkout.checkoutReport()
    val error = report.error
    val status = report.status(base?.status, connected)
    val commit = IntentFlow.field(checkout, "commit")
    val delays = base?.delays.orEmpty()
    return SyncTile(
        base?.title ?: checkout.optString("name", "Runner"),
        listOfNotNull(base?.subtitle, IntentFlow.field(checkout, "path")).joinToString(" · "),
        status,
        commit,
        if (connected) distance else "",
        if (!connected) "Offline"
        else if (delays.isEmpty()) gitTargetStand(checkout, commit, factoryHead) else null,
        messages =
            ((if (connected) base?.messages.orEmpty() else emptyList()) +
                    gitTargetMessages(checkout, connected, delays))
                .distinct(),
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
        delays = delays,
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
