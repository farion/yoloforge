package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

class IntentMcpsTest {
    @Test
    fun mcpSelectionTargetsTheIntentWithoutACommandSessionOrRunner() {
        for (state in IntentState.entries) {
            assertEquals("/v1/tasks/intent/mcps", IntentMcps.path("intent"), state.code)
            val request = IntentMcps.selectionRequest("request", 42, listOf("remote"))
            assertEquals(42, request.getValue("expected_revision").jsonPrimitive.long)
            assertEquals(
                listOf("remote"),
                request.getValue("optional_mcps").jsonArray.map { it.jsonPrimitive.content },
            )
            assertEquals(setOf("request_id", "expected_revision", "optional_mcps"), request.keys)
            assertEquals(
                0,
                IntentMcps.selectionRequest("empty", 43, emptyList())
                    .getValue("optional_mcps")
                    .jsonArray
                    .size,
            )
        }
    }
}
