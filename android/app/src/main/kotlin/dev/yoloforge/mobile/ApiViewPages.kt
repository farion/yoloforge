package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject

/** Bounded transport pages produce one coherent board; never publish partial pages. */
internal object ApiViewPages {
    fun read(query: JSONObject, reader: Api.ViewReader): JSONObject {
        val head = reader.read(query)
        if (query.optString("view") != "overview" || head.isNull("next")) return head
        val snapshot = head.getJSONObject("snapshot")
        val boot = snapshot.getString("boot_id")
        val rows = PageRows(head, "rows", "id")
        val context = listOf(
            "commands" to "id", "streams" to "id", "questions" to "id",
            "controls" to "stream_id", "session_closures" to "root_command_id",
            "prompt_deliveries" to "prompt_request_id", "compactions" to "command_id",
            "runtime_terminations" to "command_id", "manual_sessions" to null,
        ).map { (field, key) -> PageRows(snapshot, field, key) }
        val request = JSONObject(query.toString())
        val capabilities = snapshot.optJSONArray("server_capabilities")
        if (capabilities != null) {
            for (i in 0 until capabilities.length()) {
                if (capabilities.optString(i) == "overview-page-context-v1") request.put("overview_page_only", true)
            }
        }
        var next: JSONObject? = head.getJSONObject("next")
        while (next != null) {
            if (Thread.currentThread().isInterrupted) throw InterruptedException()
            val key = next.getLong("sort_key")
            val id = next.getString("id")
            val page = reader.read(request.put("before_key", key).put("before_id", id))
            val source = page.getJSONObject("snapshot")
            if (boot != source.getString("boot_id")) throw IOException("Factory restarted while loading Overview")
            next = if (page.isNull("next")) null else page.getJSONObject("next")
            if (next != null) {
                val following = next.getLong("sort_key")
                if (following > key || following == key && next.getString("id") >= id) {
                    throw IOException("Overview cursor did not advance")
                }
            }
            rows.append(page)
            for (entries in context) entries.append(source)
            for (field in listOf("intent_routing_commands", "intent_integration_activity", "intent_session_activity", "command_failed_unix_ms", "session_states", "runner_names")) {
                mergeMap(snapshot, source, field)
            }
            val totals = source.optJSONObject("token_totals")
            if (totals != null) {
                if (snapshot.isNull("token_totals")) snapshot.put("token_totals", JSONObject())
                val target = snapshot.getJSONObject("token_totals")
                mergeMap(target, totals, "by_intent")
                mergeMap(target, totals, "by_execution")
                mergeMap(target, totals, "by_session")
            }
        }
        head.put("next", JSONObject.NULL).put("previous", JSONObject.NULL)
        return head
    }

    private fun mergeMap(target: JSONObject, source: JSONObject, field: String) {
        val from = source.optJSONObject(field) ?: return
        if (target.isNull(field)) target.put(field, JSONObject())
        val entries = target.getJSONObject(field)
        for (key in from.keys()) if (!entries.has(key)) entries.put(key, from.get(key))
    }

    private class PageRows(target: JSONObject, private val field: String, private val key: String?) {
        private val rows = JSONArray()
        private val seen = HashSet<String>()

        init {
            append(target)
            target.put(field, rows)
        }

        fun append(source: JSONObject) {
            val entries = source.optJSONArray(field) ?: return
            for (i in 0 until entries.length()) {
                val id = if (key == null) entries.getString(i) else entries.getJSONObject(i).getString(key)
                if (seen.add(id)) rows.put(entries.get(i))
            }
        }
    }
}
