package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SessionModelsTest {
    @Test
    fun acceptedSelectionUpdatesIdleSessionWithoutSendingAnotherPrompt() {
        val snapshot = JSONObject()
        val command = JSONObject("""{"id":"root","agent_spec":{"profile":{"model_id":"old"}}}""")
        val body = JSONObject("""{"change":{"model":{"access_id":"provider","model_id":"new"}}}""")
        assertTrue(SessionModels.accept(snapshot, "/v1/commands/root/session-options", body, JSONObject("""{"saved":true}""")))
        assertEquals("new", SessionModels.selected(snapshot, command)?.optString("model_id"))
        assertEquals("old", command.getJSONObject("agent_spec").getJSONObject("profile").getString("model_id"))
        val reloaded = JSONObject(snapshot.toString())
        assertEquals("new", SessionModels.selected(reloaded, command)?.optString("model_id"))
    }

    @Test
    fun rejectedOrUnrelatedOptionsCannotChangeTheSelection() {
        val snapshot = JSONObject()
        val body = JSONObject("""{"change":{"model":{"access_id":"provider","model_id":"new"}}}""")
        assertFalse(SessionModels.accept(snapshot, "/v1/commands/root/session-options", body, JSONObject("""{"saved":false}""")))
        assertFalse(SessionModels.accept(snapshot, "/v1/commands/root/session-options",
            JSONObject("""{"change":{"optional_mcps":[]}}"""), JSONObject("""{"saved":true}""")))
        assertFalse(snapshot.has("session_models"))
    }

    @Test
    fun nativeSwitchHasAReadableLabelAndUnknownExtensionsRemainLiteral() {
        val source = """{"id":"msg_switch","type":"model-switched","time":{"created":42},
            "previous":{"id":"old","providerID":"provider","variant":"default"},"model":{"id":"new","providerID":"provider"}}"""
        val message = JSONObject(source)
        val original = message.toString()
        assertEquals("old / provider · default → new / provider", TranscriptNativeProjection.modelSwitch(message))
        assertEquals(original, message.toString())
        message.getJSONObject("model").put("future", "keep visible")
        assertNull(TranscriptNativeProjection.modelSwitch(message))
    }
}
