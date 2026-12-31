package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptDiagnosticsTest {
    @Test
    fun nestedKeysSortAndArraysRetainTheirOneBasedOrder() {
        val payload =
            JSONObject()
                .put("z", JSONArray().put("first").put(JSONObject().put("message", "second")))
                .put(
                    "a",
                    JSONObject().put("empty_array", JSONArray()).put("empty_object", JSONObject()),
                )
        assertEquals(
            "OpenCode:\n  a:\n    empty_array: —\n    empty_object: —\n  z:\n    1: first\n    2:\n      message: second",
            TranscriptDiagnostics.fields(payload),
        )
    }

    @Test
    fun nullAndEmptyRootValuesRemainExplicitInsteadOfDisappearing() {
        assertEquals("OpenCode: null", TranscriptDiagnostics.fields(null))
        assertEquals("OpenCode: null", TranscriptDiagnostics.fields(JSONObject.NULL))
        assertEquals("OpenCode: —", TranscriptDiagnostics.fields(JSONObject()))
        assertEquals("OpenCode: —", TranscriptDiagnostics.fields(JSONArray()))
    }

    @Test
    fun ordinaryStringsAreNeverTruncatedOrDecodedAsJson() {
        val original = "{\"not a response body\":\"" + "Original detail\n".repeat(800) + "\"}"
        assertEquals("OpenCode: $original", TranscriptDiagnostics.fields(original))
    }
}
