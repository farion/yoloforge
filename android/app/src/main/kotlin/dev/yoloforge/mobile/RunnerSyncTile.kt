package dev.yoloforge.mobile

import org.json.JSONObject

/** Join the checkout receipt to its Runner tile, retaining both sets of actions. */
internal fun runnerCheckoutTile(base: SyncTile?, checkout: JSONObject, connected: Boolean,
    distance: String, integrate: SyncAction?, hasHead: Boolean = true): SyncTile {
    val error = IntentFlow.field(checkout, "error")
    val pending = IntentFlow.field(checkout, "request").isNotEmpty()
    val status = when {
        !connected -> ProjectSync.Status.CHECKOUT_OFFLINE
        error.isNotEmpty() || base?.status == ProjectSync.Status.RETRYING -> ProjectSync.Status.RETRYING
        base?.status == ProjectSync.Status.RUNNING -> ProjectSync.Status.RUNNING
        IntentFlow.field(checkout, "phase") == "syncing" -> ProjectSync.Status.RUNNING
        base?.status == ProjectSync.Status.QUEUED -> ProjectSync.Status.QUEUED
        pending -> ProjectSync.Status.QUEUED
        else -> ProjectSync.runnerCheckoutStatus(checkout).let {
            if (it == ProjectSync.Status.CURRENT) base?.status ?: it else it
        }
    }
    val waitReason = when {
        pending && IntentFlow.field(checkout, "phase") != "syncing" ->
            if (connected) "Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners."
            else "Übernahme eingereiht; startet nach Wiederverbindung des Runners."
        IntentFlow.field(checkout, "phase") == "waiting" ->
            if (!hasHead) "Wartet auf den ersten Factory-Referenzstand."
            else "Lokaler Stand eingereicht; wartet auf Integration in den Factory-Stand."
        else -> null
    }
    return SyncTile(base?.title ?: checkout.optString("name", "Runner"),
        listOfNotNull(base?.subtitle, IntentFlow.field(checkout, "path")).joinToString(" · "),
        status, IntentFlow.field(checkout, "commit").ifEmpty { base?.commit.orEmpty() },
        if (connected) distance else "", status.runnerLabel(),
        messages = if (!connected) emptyList() else
            (base?.messages.orEmpty() + if (error.isNotEmpty()) listOf(error) else emptyList()) + listOfNotNull(waitReason),
        messageColor = if (error.isNotEmpty()) FactoryStyle.RED else base?.messageColor ?: FactoryStyle.MUTED,
        open = base?.open, action = if (connected) base?.action else null,
        secondaryAction = if (connected && runnerCheckoutTakeoverAvailable(checkout)) integrate else null,
        autoSubmitAtMs = if (!connected || pending || IntentFlow.field(checkout, "phase") != "local_changes"
            || checkout.isNull("auto_submit_at_ms")) null else checkout.optLong("auto_submit_at_ms"))
}

internal fun runnerCheckoutTakeoverAvailable(checkout: JSONObject) =
    IntentFlow.field(checkout, "request").isEmpty() && IntentFlow.field(checkout, "phase") in listOf("local_changes", "unavailable")

internal fun runnerCheckoutTakeoverLabel(checkout: JSONObject) = when {
    IntentFlow.field(checkout, "phase") == "unavailable" -> "Übernahme erneut versuchen"
    !checkout.isNull("auto_submit_at_ms") -> "Jetzt direkt übernehmen"
    else -> "Lokale Änderungen einreichen"
}
