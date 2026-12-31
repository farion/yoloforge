package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ToolPreviewTest {
    @Test
    fun inputAndOutputShareOneBudget() {
        val preview = ToolPreview(true)
        assertEquals("$ tool\nargument", preview.take("$ tool\nargument"))
        val text = "output\n".repeat(18) + "hidden"
        assertEquals("output\n".repeat(17) + "output", preview.take(text))
        assertTrue(preview.cut)
        assertEquals("", preview.take("error"))
        val full = ToolPreview(false)
        assertEquals(text, full.take(text))
        assertFalse(full.cut)
    }

    @Test
    fun exactLimitAndLongUnicodeLine() {
        val exact = ToolPreview(true)
        val text = "line\n".repeat(19) + "last"
        assertEquals(text, exact.take(text))
        assertFalse(exact.cut)
        val unicode = ToolPreview(true)
        val prefix = "x".repeat(4095)
        assertEquals(prefix, unicode.take(prefix + "🙂"))
        assertTrue(unicode.cut)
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
