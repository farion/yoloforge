package dev.yoloforge.mobile

import org.json.JSONObject

internal fun DeliveryFeedback.update(body: JSONObject, phase: DeliveryPhase) =
    update(body.optString("prompt_request_id"), body.optString("request_id"), phase)

internal fun DeliveryFeedback.observe(state: JSONObject) =
    observe(
        state.optString("prompt_request_id"),
        state.optString("operation_id"),
        state.optString("actual"),
        state.optBoolean("pending"),
    )

/** Snapshot transition projection; disconnect is a valid transition to no snapshot. */
internal object PromptDeliveryNotices {
    fun changed(
        previous: JSONObject?,
        fresh: JSONObject?,
        feedback: DeliveryFeedback? = null,
    ): List<String> {
        val known = LinkedHashMap<String, JSONObject>()
        for (row in rows(previous)) {
            val id = row.optString("prompt_request_id")
            if (id.isNotEmpty()) known.putIfAbsent(id, row)
        }
        return rows(fresh).mapNotNull { state ->
            if (feedback?.observe(state) == true) return@mapNotNull null
            val error = state.optString("error")
            if (state.isNull("error") || error.isEmpty()) return@mapNotNull null
            val old = known[state.optString("prompt_request_id")]
            if (
                old == null ||
                    state.optString("operation_id") != old.optString("operation_id") ||
                    error != old.optString("error")
            )
                error
            else null
        }
    }

    private fun rows(snapshot: JSONObject?): List<JSONObject> {
        val array = snapshot?.optJSONArray("prompt_deliveries") ?: return emptyList()
        return (0 until array.length()).mapNotNull { array.optJSONObject(it) }
    }
}
