package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentModelsTest {
    @Test
    fun queuedSelectionDoesNotResubmitTheIntentOrItsOtherSettings() {
        val model = JSONObject("""{"access_id":"openai","model_id":"gpt-6.2-sol"}""")
        val reasoning = JSONObject("""{"mode":"inherit"}""")
        val request = IntentModels.selectionRequest("request", 7, model, reasoning)
        assertEquals(7, request.getLong("expected_revision"))
        assertEquals("gpt-6.2-sol", request.getJSONObject("implementer").getString("model_id"))
        assertEquals(
            setOf("request_id", "expected_revision", "implementer", "reasoning"),
            request.keys().asSequence().toSet(),
        )
        request.getJSONObject("implementer").put("model_id", "changed-copy")
        assertEquals("gpt-6.2-sol", model.getString("model_id"))
    }

    @Test
    fun waitingIntentsCanChangeModelButStartedAndFinishedWorkCannot() {
        val ticket = JSONObject("""{"status":"waiting_capacity","draft":false}""")
        assertTrue(IntentModels.editable(ticket))
        ticket.put("execution_command", "active-command")
        assertFalse(IntentModels.editable(ticket))
        ticket.remove("execution_command")
        ticket.put("requested_session", "session")
        assertFalse(IntentModels.editable(ticket))
        ticket.remove("requested_session")
        for (state in listOf("done", "cancelled", "in_progress")) {
            ticket.put("status", state)
            assertFalse(IntentModels.editable(ticket))
        }
        ticket.put("status", "draft")
        assertFalse(IntentModels.editable(ticket))
        ticket.put("status", "waiting_capacity").put("draft", true)
        assertFalse(IntentModels.editable(ticket))
    }
}
