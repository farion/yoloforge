package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Project only the exact title/MCP response; all other JSON stays literal. */
internal object TranscriptOrchestratorTitle {
    data class Result(val title: String, val mcps: List<String>)

    fun parse(body: String): Result? {
        if (!TranscriptJson.isDocument(body)) return null
        val value = try { JSONObject(body) } catch (_: org.json.JSONException) { return null }
        if (value.length() != 2) return null
        val title = value.opt("intent_title") as? String ?: return null
        val mcps = value.opt("required_mcps") as? JSONArray ?: return null
        val names = (0 until mcps.length()).map { mcps.opt(it) as? String ?: return null }
        return Result(title, names)
    }
}
