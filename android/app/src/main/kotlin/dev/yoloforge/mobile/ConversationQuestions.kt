package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Full forms are scoped to one conversation, not mixed into global metadata. */
internal class ConversationQuestions {
    private val details = LinkedHashMap<String, JSONObject>()
    private val refresh = LinkedHashSet<String>()

    fun read(
        client: Api,
        headers: List<JSONObject>,
        sources: Set<String>,
        preferred: String?,
        poll: Boolean,
    ): List<JSONObject> {
        val selected = LinkedHashMap<String, JSONObject>()
        for (row in headers) if (belongs(row, sources, preferred))
            selected[row.getString("id")] = row
        val wanted = LinkedHashSet<String>()
        if (preferred != null && preferred !in selected && preferred !in details)
            wanted.add(preferred)
        for ((id, row) in selected) {
            if (!metadata(row)) remember(row) else if (!current(details[id], row)) wanted.add(id)
        }
        if (poll) {
            for (id in refresh) {
                if (id !in selected && belongs(requireNotNull(details[id]), sources, preferred))
                    wanted.add(id)
            }
        }
        if (wanted.isNotEmpty()) {
            val ids = wanted.take(25)
            val result =
                client.requestJson(
                    "POST",
                    "/v1/questions/details",
                    JSONObject().put("ids", JSONArray(ids)),
                )
            if (result !is JSONArray) throw JSONException("Invalid question details response")
            val received = LinkedHashMap<String, JSONObject>()
            for (row in IntentFlow.records(result)) {
                val id = row.getString("id")
                if (
                    id !in ids ||
                        metadata(row) ||
                        received.put(id, row) != null ||
                        !belongs(row, sources, preferred)
                ) {
                    throw JSONException("Question details outside the selected conversation")
                }
            }
            if (received.size != ids.size)
                throw JSONException("Incomplete question details response")
            for (row in received.values) remember(row)
        }
        return details.values.filter { row ->
            val header = selected[row.optString("id")]
            belongs(row, sources, preferred) && (header == null || current(row, header))
        }
    }

    private fun remember(row: JSONObject) {
        val id = row.optString("id")
        val previous = details[id]
        if (
            current(previous, row) &&
                requireNotNull(previous).optLong("revision") > row.optLong("revision")
        )
            return
        details.remove(id)
        details[id] = row
        if (
            OpenCodeQuestion.isOpen(row) ||
                IntentFlow.answerQueued(row) ||
                row.optString("state") == "unknown"
        ) {
            refresh.add(id)
        } else {
            refresh.remove(id)
        }
        if (details.size > 64) {
            val oldest = details.keys.first()
            details.remove(oldest)
            refresh.remove(oldest)
        }
    }

    private fun current(detail: JSONObject?, header: JSONObject): Boolean =
        detail != null && detail.optLong("revision") >= header.optLong("revision")

    private fun belongs(row: JSONObject, sources: Set<String>, preferred: String?): Boolean =
        row.optString("id") == preferred || row.optString("command_id") in sources

    companion object {
        fun metadata(row: JSONObject): Boolean {
            val external = IntentFlow.child(row, "external")
            val payload = IntentFlow.child(external, "payload") ?: return false
            return payload.optBoolean("_factory_metadata_only") ||
                !payload.has("fields") &&
                    IntentFlow.field(external, "kind") == "form" &&
                    payload.has("questions")
        }
    }
}
