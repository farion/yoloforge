package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject

/** Reuse only metadata the same server boot explicitly declared unchanged. */
internal class SharedDesktopMetadata {
    private data class Entry(
        val scope: String,
        val boot: String,
        val cursor: Long,
        val projects: String,
        val names: String,
        val picker: String,
    )

    private var cached: Entry? = null

    fun read(query: JSONObject, reader: (JSONObject) -> JSONObject): JSONObject {
        val scope = scope(query)
        val previous = synchronized(this) { cached?.takeIf { it.scope == scope } }
        val request = JSONObject(query.toString())
        request.remove("shared_since")
        request.remove("shared_boot")
        if (previous != null) {
            request.put("shared_since", previous.cursor).put("shared_boot", previous.boot)
        }
        val response = reader(request)
        val snapshot = response.getJSONObject("snapshot")
        val capabilities = snapshot.optJSONArray("server_capabilities") ?: JSONArray()
        val boot = snapshot.optString("boot_id")
        val cursor = snapshot.optLong("event_cursor")
        if (contains(capabilities, UNCHANGED)) {
            if (previous == null || previous.boot != boot || previous.cursor > cursor) {
                synchronized(this) { if (cached === previous) cached = null }
                throw IOException("Shared desktop metadata boundary changed")
            }
            snapshot.put("projects", JSONArray(previous.projects))
            snapshot.put("runner_names", JSONObject(previous.names))
            val observations = response.optJSONObject("project_picker")
            val picker = JSONObject(previous.picker)
            if (observations != null)
                for (id in observations.keys()) {
                    val entry = picker.optJSONObject(id) ?: continue
                    val observation = observations.getJSONObject(id)
                    for (field in listOf("validation_script", "validation_script_observation")) {
                        entry.remove(field)
                        if (observation.has(field)) entry.put(field, observation.get(field))
                    }
                }
            response.put("project_picker", picker)
        }
        synchronized(this) {
            if (contains(capabilities, CAPABILITY)) {
                val next =
                    Entry(
                        scope,
                        boot,
                        cursor,
                        (snapshot.optJSONArray("projects") ?: JSONArray()).toString(),
                        (snapshot.optJSONObject("runner_names") ?: JSONObject()).toString(),
                        (response.optJSONObject("project_picker") ?: JSONObject()).toString(),
                    )
                if (
                    cached?.let { it.scope == scope && it.boot == boot && it.cursor > cursor } !=
                        true
                )
                    cached = next
            } else cached = null
        }
        return response
    }

    private fun scope(query: JSONObject): String =
        JSONObject()
            .apply {
                for (field in
                    listOf("project", "navigation_project", "overview_project", "direct")) put(
                    field,
                    query.opt(field),
                )
                put("overview", query.optString("view") == "overview")
            }
            .toString()

    private fun contains(values: JSONArray, value: String): Boolean =
        (0 until values.length()).any { values.optString(it) == value }

    companion object {
        const val CAPABILITY = "shared-desktop-metadata-v1"
        const val UNCHANGED = "shared-desktop-metadata-unchanged-v1"
    }
}
