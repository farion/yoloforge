package dev.yoloforge.mobile

import org.json.JSONObject

internal class IntentHistoryRead(
    val context: JSONObject,
    val inputs: JSONObject,
    val events: JSONObject,
    val document: JSONObject? = null,
)

/** Only live reads may use bounded tails; a gap requires one consistent replacement. */
internal fun Api.intentHistoryRead(
    id: String,
    initial: Boolean,
    lastInput: Long,
    lastEvent: Long,
): IntentHistoryRead {
    val path = "/v1/desktop/intents/$id/context"
    if (!initial) {
        val inputs = request("GET", "/v1/tasks/$id/inputs", null)
        if (!IntentHistoryPolicy.hasGap(inputs.optLong("next_before"), lastInput)) {
            val events = request("GET", "/v1/tasks/$id/history", null)
            if (!IntentHistoryPolicy.hasGap(events.optLong("next_before"), lastEvent)) {
                return IntentHistoryRead(request("GET", path, null), inputs, events)
            }
        }
    }
    return readCompleteIntentDocument(id) { request("GET", it, null) }
}

internal fun readCompleteIntentDocument(
    id: String,
    request: (String) -> JSONObject,
): IntentHistoryRead {
    val document = request("/v1/desktop/intents/$id/context?complete=true")
    val context = document.getJSONObject("context")
    val inputs = document.getJSONObject("inputs")
    val events = document.getJSONObject("history")
    check(
        document.getJSONObject("payload").getString("id") == id &&
            context.getJSONObject("intent").getString("id") == id &&
            listOf(context, inputs, events).all {
                it.isNull("next_before") || it.getLong("next_before") == 0L
            }
    ) {
        "Die Factory hat keinen vollständigen Intent-Verlauf geliefert."
    }
    return IntentHistoryRead(context, inputs, events, document)
}
