package dev.yoloforge.mobile

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/** Entry-level reconciliation uses the same revisioned catalog and remote API as desktop. */
internal suspend fun AdministrationViewModel.writeMcp(
    editor: SettingsEntryEditor,
    document: SettingsDocument,
    remote: Boolean,
    path: String,
    body: JsonObject,
): JsonElement {
    try {
        return exchange("PUT", path, body)
    } catch (failure: Api.HttpFailure) {
        if (failure.status != 409) throw failure
        val latest = exchange("GET", if (remote) "/v1/mcp/remote" else "/v1/mcp/local")
        val entries =
            if (remote) (latest as JsonArray).map { it as JsonObject }
            else (latest as JsonObject).settingsEntries()
        val entry = entries.find { it.settingsText("id") == editor.key }
        if (!remote) document.load(read = { latest as JsonObject }, force = true)
        if (entry != null)
            editor.receiveConflict(if (remote) remoteMcpEditor(entry) else localMcpEditor(entry))
        throw failure
    }
}
