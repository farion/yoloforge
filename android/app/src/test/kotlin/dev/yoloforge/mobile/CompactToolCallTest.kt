package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class CompactToolCallTest {
    @Test fun listUsesOnlyNameAndPrimaryInputForEveryStatus() {
        for (status in listOf("pending", "streaming", "running", "completed", "error")) {
            val part = JSONObject("""{"name":"shell","state":{"input":{"command":"echo  first\n  second","description":"not primary"},"output":"secret output","error":"secret error"}}""")
            part.getJSONObject("state").put("status", status)
            val before = part.toString()
            val call = CompactToolCall.from(part, "unnamed")
            assertEquals("shell echo first second", call.text)
            assertEquals(status, call.status)
            assertEquals(before, part.toString())
        }
    }

    @Test fun pathsPatternsAndRawStreamingInputHaveConsistentPrecedence() {
        fun input(name: String, raw: Any) = CompactToolCall.from(
            JSONObject().put("name", name).put("state", JSONObject().put("input", raw)), "unnamed").input
        assertEquals("file.kt", input("read", JSONObject("""{"file_path":"file.kt","description":"not primary"}""")))
        assertEquals("needle", input("grep", JSONObject("""{"pattern":"needle","path":""}""")))
        assertEquals("", input("shell", """{"command":"partial"""))
        assertEquals("raw input", input("custom", "raw\ninput"))
    }

    @Test fun fullDialogProjectionStillContainsCompleteParametersOutputAndErrors() {
        val tail = "output\n".repeat(80) + "last output"
        val part = JSONObject("""{"name":"shell","state":{"status":"error","input":{"command":"echo hi","extra":"full parameter"},"error":"full error"}}""")
        part.getJSONObject("state").put("output", tail)
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "key", null)
        val full = ToolCardProjection.from(activity, false) { "label:$it" }
        assertFalse(full.cut)
        assertTrue(full.lines.any { it.text.contains("full parameter") })
        assertEquals(tail, full.lines.single { it.key == "output" }.text)
        assertEquals("full error", full.lines.single { it.key == "error" }.text)
    }
}
