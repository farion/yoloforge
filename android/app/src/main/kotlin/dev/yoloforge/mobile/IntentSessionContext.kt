package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Intent-scoped historical runs follow the same ownership and revision rules as Desktop. */
internal object IntentSessionContext {
    fun integrationPending(snapshot: JSONObject?, ticket: JSONObject?): Boolean {
        val context = snapshot?.optJSONObject("_intent_context") ?: return false
        return IntentFlow.field(context.optJSONObject("intent"), "id") ==
            IntentFlow.field(ticket, "id") && context.optBoolean("integration_pending")
    }

    fun read(client: Api, intent: String): JSONObject? {
        val context =
            try {
                client.optionalObject(path(intent))
            } catch (failure: Api.HttpFailure) {
                if (failure.status != 404) throw failure
                null
            } ?: return null
        if (intent != IntentFlow.field(context.optJSONObject("intent"), "id")) return null
        var before = context.optLong("next_before")
        while (before > 0) {
            if (Thread.currentThread().isInterrupted) throw InterruptedException()
            val older = client.request("GET", "${path(intent)}?before=$before", null)
            for (key in listOf("commands", "streams", "questions")) {
                context.put(key, merge(older.optJSONArray(key), context.optJSONArray(key)))
            }
            mergeReviewOutcomes(context, older, false)
            val next = older.optLong("next_before")
            check(next < before) { "Intent context cursor did not advance" }
            before = next
        }
        return context
    }

    fun refreshIntegration(client: Api, intent: String, cached: JSONObject): JSONObject {
        val latest = client.optionalObject(path(intent))
        if (latest == null || intent != IntentFlow.field(latest.optJSONObject("intent"), "id"))
            return cached
        return refreshPhases(cached, latest)
    }

    fun refreshPhases(cached: JSONObject, latest: JSONObject): JSONObject {
        val context = cached.shallowCopy()
        val intent = latest.optJSONObject("intent")
        if (
            intent != null &&
                intent.optString("id") == IntentFlow.field(cached.optJSONObject("intent"), "id") &&
                intent.optLong("revision") >=
                    (cached.optJSONObject("intent")?.optLong("revision") ?: 0)
        )
            context.put("intent", intent)
        for (key in listOf("commands", "streams", "questions")) {
            context.put(key, merge(cached.optJSONArray(key), latest.optJSONArray(key)))
        }
        context.put("integration", latest.optJSONObject("integration"))
        context.put("integration_pending", latest.optBoolean("integration_pending"))
        mergeReviewOutcomes(context, latest, true)
        return context
    }

    private fun mergeReviewOutcomes(context: JSONObject, page: JSONObject, overwrite: Boolean) {
        val source = page.optJSONObject("review_outcomes") ?: return
        val existing = context.optJSONObject("review_outcomes")
        val outcomes = (if (overwrite) existing?.shallowCopy() else existing) ?: JSONObject()
        for (id in source.keys()) if (overwrite || !outcomes.has(id))
            outcomes.put(id, source.getString(id))
        context.put("review_outcomes", outcomes)
    }

    fun apply(fresh: JSONObject, context: JSONObject?, cached: Boolean) {
        if (context == null) return
        val intent = context.optJSONObject("intent")
        if (intent != null && fresh.has("tickets"))
            fresh.put("tickets", merge(JSONArray().put(intent), fresh.optJSONArray("tickets")))
        val commands =
            IntentFlow.records(
                    merge(context.optJSONArray("commands"), fresh.optJSONArray("commands"))
                )
                .sortedWith(
                    compareBy<JSONObject> { it.optLong("created_unix_ms") }
                        .thenBy { it.optString("id") }
                )
        fresh.put("commands", JSONArray(commands))
        fresh.put("streams", merge(context.optJSONArray("streams"), fresh.optJSONArray("streams")))
        val questions =
            IntentFlow.records(context.optJSONArray("questions")).filter {
                !cached || it.optString("state") == "answered"
            }
        fresh.put(
            "questions",
            merge(JSONArray(questions), fresh.optJSONArray("questions"), currentMetadata = true),
        )
        fresh.put("_intent_context", context)
    }

    fun merge(
        history: JSONArray?,
        current: JSONArray?,
        currentMetadata: Boolean = false,
    ): JSONArray {
        val rows = LinkedHashMap<String, JSONObject>()
        for (row in IntentFlow.records(history)) rows[row.optString("id")] = row
        for (row in IntentFlow.records(current)) {
            val id = row.optString("id")
            val stored = rows[id]
            if (
                stored == null ||
                    row.optLong("revision") > stored.optLong("revision") ||
                    row.optLong("revision") == stored.optLong("revision") &&
                        (!currentMetadata && !ConversationQuestions.metadata(row) ||
                            ConversationQuestions.metadata(stored))
            )
                rows[id] = row
        }
        return JSONArray(rows.values)
    }

    private fun path(intent: String): String = "/v1/desktop/intents/$intent/context"
}
