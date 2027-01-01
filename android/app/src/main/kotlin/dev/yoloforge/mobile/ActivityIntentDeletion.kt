package dev.yoloforge.mobile

import org.json.JSONObject

internal fun MainActivity.applyIntentDeletion(id: String, pending: JSONObject, endpoint: String) {
    val key = IntentFlow.field(pending, "draft_path")
    val closesEditor = composing && key.isNotEmpty() && key == draftKey()
    if (closesEditor) composing = false
    val draft = key == IntentDraftState.editKey(endpoint, id)
    val cleared = !draft || runCatching { vault.put(key, null) }.isSuccess
    loadedView?.removeIntent(id)

    // Close the route (and cancel its reads) before reconciliation queries the Factory.
    if (openTicket == id || closesEditor) showSection()
    markSnapshotDirty()

    toast(
        when {
            !draft -> "Intent gelöscht."
            cleared -> "Entwurf gelöscht."
            else -> "Entwurf gelöscht. Die lokale Kopie konnte nicht entfernt werden."
        }
    )
}
