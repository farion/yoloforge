package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptNativeProjectionTest {
    @Test
    fun nativeContentArrayTakesPrecedenceAndNonArrayContentFallsBackToParts() {
        val content = JSONArray().put(JSONObject().put("type", "text").put("text", "content"))
        val parts = JSONArray().put(JSONObject().put("type", "text").put("text", "parts"))
        val message = JSONObject().put("content", content).put("parts", parts)
        assertSame(content, TranscriptNativeProjection.nativeParts(message))
        message.put("content", "plain string")
        assertSame(parts, TranscriptNativeProjection.nativeParts(message))
        message.remove("parts")
        assertNull(TranscriptNativeProjection.nativeParts(message))
    }

    @Test
    fun emptyPartsRequireExactlyTwoFieldsAndNeverCoerceWrongTypes() {
        assertTrue(
            TranscriptNativeProjection.emptyTextPart(JSONObject("""{"type":"text","text":""}"""))
        )
        for (source in
            listOf(
                """{"type":"text"}""",
                """{"type":"text","text":null}""",
                """{"type":"text","text":0}""",
                """{"type":"text","text":"","future":"Preserve me"}""",
                """{"type":"reasoning","text":""}""",
            )) assertFalse(source, TranscriptNativeProjection.emptyTextPart(JSONObject(source)))
        assertFalse(TranscriptNativeProjection.emptyTextPart(null))
    }

    @Test
    fun plainAssistantTextRetainsJavaTrimAndRejectsToolOrUnknownParts() {
        val message =
            JSONObject()
                .put("text", "\u2003 Original ")
                .put(
                    "parts",
                    JSONArray().put(JSONObject().put("type", "text").put("text", " Second \u2003")),
                )
        assertEquals(
            "\u2003 Original \n Second \u2003",
            TranscriptNativeProjection.plainAssistantText(message),
        )
        message.getJSONArray("parts").put(JSONObject().put("type", "tool").put("name", "read"))
        assertEquals("", TranscriptNativeProjection.plainAssistantText(message))
    }

    @Test
    fun turnCompletionDoesNotTreatToolCallCompletionOrRetryAsAnEndedTurn() {
        for (source in
            listOf(
                """{"type":"assistant","finish":"tool-calls","time":{"completed":2}}""",
                """{"type":"assistant","retry":{"attempt":1}}""",
                """{"type":"assistant","text":"done","time":{"created":2,"completed":1}}""",
                """{"type":"user","finish":"stop","time":{"completed":2}}""",
            )) assertFalse(
            source,
            TranscriptNativeProjection.activityTurnComplete(JSONObject(source)),
        )
        assertTrue(
            TranscriptNativeProjection.activityTurnComplete(
                JSONObject("""{"type":"idle","outcome":"interrupted"}""")
            )
        )
    }

    @Test
    fun toolNamesAndArgumentsRetainJavaTrimBoundariesAndDoNotCoerceJsonNumbers() {
        val part = JSONObject().put("name", " ").put("tool", "\u2003")
        assertEquals("\u2003", TranscriptToolHeading.name(part))
        part.put("name", " bash ")
        assertEquals(" bash ", TranscriptToolHeading.name(part))
        assertFalse(TranscriptToolHeading.shell(TranscriptToolHeading.name(part)))
        part.put("name", "read").put("state", JSONObject().put("status", "completed"))
        val heading =
            TranscriptToolHeading.project(
                part,
                JSONObject().put("path", 42).put("description", " Original "),
                { "label" },
            )
        assertEquals("description", heading.argumentKey)
        assertEquals("$ read  Original ", heading.text)
        assertFalse(heading.showRawInput)
    }
}
