package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptToolKeyTest {
    private fun tool(id: String, name: String = "read"): JSONObject =
        JSONObject().put("type", "tool").put("callId", id).put("name", name)

    @Test
    fun stableCallIdSurvivesInsertedPartsAndReturnsItsCurrentIndexAndOriginalSnapshot() {
        val selected = tool("selected")
        val message = JSONObject().put("parts", JSONArray().put(tool("other")).put(selected))
        val key = OpenCodeTranscript.ToolKey("native-message", 0, "selected")
        val activity = requireNotNull(key.resolve(message))
        assertSame(selected, activity.value)
        assertEquals("native-message/1", activity.key)
        assertEquals(OpenCodeTranscript.ToolKey("native-message", 1, "selected"), activity.toolKey)
        assertEquals("tool", activity.kind)
    }

    @Test
    fun sameIdOnANonToolPartCannotReplaceTheActualSelectedTool() {
        val nonTool =
            JSONObject().put("type", "text").put("callId", "selected").put("text", "Keep visible")
        val selected = tool("selected", "bash")
        val message = JSONObject().put("content", JSONArray().put(nonTool).put(selected))
        val activity =
            requireNotNull(OpenCodeTranscript.ToolKey("message", 0, "selected").resolve(message))
        assertSame(selected, activity.value)
        assertEquals("command", activity.kind)
    }

    @Test
    fun missingStableIdDoesNotOpenAnotherToolAndIndexOnlyKeysNeverSearchElsewhere() {
        val message =
            JSONObject()
                .put("parts", JSONArray().put(JSONObject().put("type", "text")).put(tool("other")))
        assertNull(OpenCodeTranscript.ToolKey("message", 1, "missing").resolve(message))
        assertNull(OpenCodeTranscript.ToolKey("message", 0, "").resolve(message))
        assertSame(
            message.getJSONArray("parts").getJSONObject(1),
            requireNotNull(OpenCodeTranscript.ToolKey("message", 1, "").resolve(message)).value,
        )
    }

    @Test
    fun nativeShellSelectionKeepsOriginalCommandAndNestedOutput() {
        val message =
            JSONObject()
                .put("type", "shell")
                .put("command", "printf original")
                .put("output", JSONObject().put("output", "Original output\nSecond line"))
        val activity =
            requireNotNull(OpenCodeTranscript.ToolKey("shell-message", -1, "").resolve(message))
        assertEquals("printf original", activity.command)
        assertEquals("Original output\nSecond line", activity.output)
        assertSame(message, activity.value)
        assertEquals(OpenCodeTranscript.ToolKey("shell-message", -1, ""), activity.toolKey)
    }

    @Test
    fun syntheticShellResultRetainsQuotedCommandAndCompleteMultilineOutput() {
        val message =
            JSONObject()
                .put("type", "synthetic")
                .put(
                    "text",
                    "<background-result kind='shell' id='job' command=\"printf original\">\nOriginal output\nSecond line\n</background-result>",
                )
        val activity =
            requireNotNull(OpenCodeTranscript.ToolKey("shell-message", -1, "").resolve(message))
        assertEquals("printf original", activity.command)
        assertEquals("Original output\nSecond line", activity.output)
        assertSame(message, activity.value)
        assertNull(
            OpenCodeTranscript.ToolKey("other-message", -1, "")
                .resolve(JSONObject().put("type", "user").put("text", "not a shell result"))
        )
    }

    @Test
    fun findsTheSameCallWhenLivePartsMove() {
        val key = OpenCodeTranscript.ToolKey("message", 0, "selected")
        val snapshot =
            JSONObject(
                """
                {"content":[{"type":"tool","callId":"selected","state":{"status":"running"}}]}
                
                """
                    .trimIndent()
            )
        assertTrue(requireNotNull(key.resolve(snapshot)).running())
        val next =
            JSONObject(
                """
                {"content":[{"type":"tool","callId":"neighbor","state":{"status":"running"}},
                {"type":"tool","callId":"selected","state":{"status":"completed","output":"last output"}}]}
                
                """
                    .trimIndent()
            )
        val selected = requireNotNull(key.resolve(next))
        assertFalse(selected.running())
        assertEquals("last output", selected.value.getJSONObject("state").getString("output"))
        assertNull(OpenCodeTranscript.ToolKey("message", 0, "absent").resolve(next))
    }
}
