package dev.yoloforge.mobile

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

object IntentMcps {
    const val CAPABILITY = "intent-mcp-selection-v1"

    fun path(intent: String): String = "/v1/tasks/$intent/mcps"

    fun selectionRequest(
        requestId: String,
        revision: Long,
        selected: Collection<String>,
    ): JsonObject = buildJsonObject {
        put("request_id", requestId)
        put("expected_revision", revision)
        put("optional_mcps", JsonArray(selected.map(::JsonPrimitive)))
    }
}
