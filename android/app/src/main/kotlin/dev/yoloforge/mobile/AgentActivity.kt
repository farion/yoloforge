package dev.yoloforge.mobile

import org.json.JSONObject

/** Snapshot-only count retained for Java callers and parity tests. */
internal object AgentActivity {
    fun count(snapshot: JSONObject): Int {
        val online = objects(snapshot, "runners").filter { it.optString("connection") == "online" }.map { it.optString("id") }.toSet()
        val paused = objects(snapshot, "controls").filter { it.optString("state") != "released" }.map { it.optString("stream_id") }.toSet()
        val waiting = objects(snapshot, "questions").filter { it.optString("state") in listOf("pending", "rejected") }
            .map { it.optString("command_id") }.toSet()
        val terminating = objects(snapshot, "runtime_terminations").map { it.optString("command_id") }.toSet()
        val closed = objects(snapshot, "session_closures").map { it.optString("root_command_id") }.toSet()
        return objects(snapshot, "commands").count { command ->
            val continuation = command.optJSONObject("agent_spec")?.optJSONObject("continuation")
            val root = if (continuation == null) command.optString("id") else continuation.optString("root_command_id")
            val progress = command.optJSONObject("agent_progress")
            command.optString("kind") == "run_agent" && command.optString("state") == "accepted" &&
                command.optString("runner_id") in online && command.optString("stream_id") !in paused &&
                command.optString("id") !in waiting && command.optString("id") !in terminating &&
                root !in closed && (progress == null || progress.optString("phase") in listOf("starting", "running", "finalizing"))
        }
    }

    private fun objects(source: JSONObject, key: String): List<JSONObject> {
        val items = source.optJSONArray(key) ?: return emptyList()
        return (0 until items.length()).mapNotNull { items.optJSONObject(it) }
    }
}
