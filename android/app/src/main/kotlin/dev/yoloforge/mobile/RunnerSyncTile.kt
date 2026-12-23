package dev.yoloforge.mobile

import org.json.JSONObject

/** Join the checkout receipt to its Runner tile, retaining both sets of actions. */
internal fun runnerCheckoutTile(base: SyncTile?, checkout: JSONObject, connected: Boolean,
    distance: String, integrate: SyncAction?): SyncTile {
    val error = IntentFlow.field(checkout, "error")
    val pending = IntentFlow.field(checkout, "request").isNotEmpty()
    val status = when {
        error.isNotEmpty() || base?.status == ProjectSync.Status.RETRYING -> ProjectSync.Status.RETRYING
        !connected -> ProjectSync.Status.CHECKOUT_OFFLINE
        base?.status == ProjectSync.Status.RUNNING -> ProjectSync.Status.RUNNING
        base?.status == ProjectSync.Status.QUEUED -> ProjectSync.Status.QUEUED
        else -> ProjectSync.runnerCheckoutStatus(checkout).let {
            if (it == ProjectSync.Status.CURRENT) base?.status ?: it else it
        }
    }
    return SyncTile(base?.title ?: checkout.optString("name", "Runner"),
        listOfNotNull(base?.subtitle, IntentFlow.field(checkout, "path")).joinToString(" · "),
        status, IntentFlow.field(checkout, "commit"), distance, status.runnerLabel(),
        messages = (base?.messages.orEmpty() + if (error.isNotEmpty()) listOf(error) else emptyList()) +
            if (pending) listOf("Integration gespeichert; wartet auf den Runner.") else emptyList(),
        messageColor = if (error.isNotEmpty()) FactoryStyle.RED else base?.messageColor ?: FactoryStyle.MUTED,
        open = base?.open, action = base?.action, secondaryAction = if (pending) null else integrate,
        autoSubmitAtMs = if (!connected || checkout.isNull("auto_submit_at_ms")) null else checkout.optLong("auto_submit_at_ms"))
}
