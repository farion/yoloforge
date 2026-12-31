package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Project only the exact title/MCP response; all other JSON stays literal. */
internal object TranscriptOrchestratorTitle {
    data class Result(val title: String, val mcps: List<String>)

    fun parse(body: String, prompt: String = "", choices: JSONArray? = null): Result? {
        if (!TranscriptJson.isDocument(body)) return null
        val value =
            try {
                JSONObject(body)
            } catch (_: org.json.JSONException) {
                return null
            }
        if (value.length() != 2) return null
        val title = value.opt("intent_title") as? String ?: return null
        val mcps = value.opt("required_mcps") as? JSONArray ?: return null
        val ids = (0 until mcps.length()).map { mcps.opt(it) as? String ?: return null }
        if (ids.isEmpty()) return Result(title, ids)
        // Use the names offered for this run, including MCPs renamed since then.
        val prefix = "Optional MCPs (ID → display name): "
        val offered =
            prompt
                .lineSequence()
                .firstOrNull { it.startsWith(prefix) }
                ?.let {
                    try {
                        JSONObject(it.removePrefix(prefix))
                    } catch (_: org.json.JSONException) {
                        null
                    }
                }
        val names =
            if (offered == null) DirectOptions.mcpNames(mcps, choices)
            else ids.map { id -> (offered.opt(id) as? String)?.takeIf { it.isNotBlank() } ?: id }
        return Result(title, names)
    }
}
