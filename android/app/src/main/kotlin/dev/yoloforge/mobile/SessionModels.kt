package dev.yoloforge.mobile

import org.json.JSONObject

/** Next-turn selection is not the immutable profile of an earlier response. */
internal object SessionModels {
    fun selected(snapshot: JSONObject?, command: JSONObject?): JSONObject? =
        snapshot?.optJSONObject("session_models")?.optJSONObject(IntentFlow.root(command))

    fun accept(snapshot: JSONObject?, path: String, body: JSONObject, result: JSONObject): Boolean {
        if (snapshot == null || !result.optBoolean("saved") ||
            !path.startsWith("/v1/commands/") || !path.endsWith("/session-options")) return false
        val model = body.optJSONObject("change")?.optJSONObject("model") ?: return false
        val root = path.split('/').getOrNull(3)?.takeIf { it.isNotEmpty() } ?: return false
        val models = snapshot.optJSONObject("session_models") ?: JSONObject().also {
            snapshot.put("session_models", it)
        }
        models.put(root, JSONObject(model.toString()))
        return true
    }
}
