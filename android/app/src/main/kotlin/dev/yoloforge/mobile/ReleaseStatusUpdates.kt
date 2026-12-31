package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Reuse durable release events; never refetch history to update status. */
internal class ReleaseStatusUpdates {
    private val updates = linkedMapOf<String, JSONObject>()

    fun clear() = updates.clear()

    fun hasRunning(project: String?, overview: JSONObject?): Boolean {
        val history = IntentFlow.records(overview?.optJSONArray("history"))
        return history.any { run ->
            run.optString("status") == "running" &&
                (updates[run.optString("id")]?.optString("status") ?: "running") == "running"
        } ||
            updates.values.any { run ->
                run.optString("project") == project &&
                    run.optString("status") == "running" &&
                    history.none {
                        it.optString("id") == run.optString("id") &&
                            it.optString("status") != "running"
                    }
            }
    }

    fun observe(run: JSONObject): Boolean {
        val id = run.optString("id")
        val status = run.optString("status")
        if (
            id.isEmpty() ||
                run.optString("project").isEmpty() ||
                status !in setOf("running", "succeeded", "failed", "cancelled")
        )
            return false
        val old = updates[id]
        if (old != null && old.optString("status") != "running" && status == "running") return false
        updates[id] = JSONObject(run.toString())
        return true
    }

    fun merge(
        overview: JSONObject,
        historical: Boolean = false,
        project: String? = null,
        paused: Boolean? = null,
    ) {
        val history = IntentFlow.records(overview.optJSONArray("history")).toMutableList()
        val owner = project ?: history.firstOrNull()?.optString("project") ?: return
        for (run in history) {
            if (run.optString("status") != "running" && updates.containsKey(run.optString("id")))
                observe(run)
        }
        var changed = false
        for (run in updates.values.filter { it.optString("project") == owner }) {
            val index = history.indexOfFirst { it.optString("id") == run.optString("id") }
            if (index >= 0) {
                val old = history[index]
                if (old.optString("status") != "running" && run.optString("status") == "running")
                    continue
                val next = JSONObject(run.toString())
                if (next.isNull("tag") && !old.isNull("tag")) next.put("tag", old.get("tag"))
                history[index] = next
                changed = true
            } else if (!historical) {
                history.add(JSONObject(run.toString()))
                changed = true
            }
        }
        if (changed) {
            history.sortByDescending { it.optLong("started_unix_ms") }
            overview.put("history", JSONArray(history))
            overview.put(
                "busy",
                paused == true || history.any { it.optString("status") == "running" },
            )
        }
    }
}
