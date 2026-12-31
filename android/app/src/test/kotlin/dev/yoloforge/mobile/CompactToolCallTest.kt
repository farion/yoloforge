package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class CompactToolCallTest {
    @Test
    fun patchRowsShowEveryFileForStructuredAndRawInputWithoutPatchBodies() {
        val patch =
            "*** Begin Patch\r\n*** Update File: src/Grüße.rs\r\n@@\r\n-old\r\n+secret body\r\n" +
                "*** Move to: src/neu.rs\r\n*** Add File: notes.txt\r\n+secret body\r\n*** Delete File: obsolete.txt\r\n*** End Patch"
        for (name in listOf("patch", "apply_patch")) {
            for (status in listOf("pending", "streaming", "running", "completed", "error")) {
                for (input in
                    listOf(
                        patch,
                        JSONObject().put("patchText", patch).put("description", "not the file"),
                    )) {
                    val part =
                        JSONObject()
                            .put("name", name)
                            .put("state", JSONObject().put("status", status).put("input", input))
                    val before = part.toString()
                    val call = CompactToolCall.from(part, "unnamed")
                    assertEquals(
                        "$name src/Grüße.rs, src/neu.rs, notes.txt, obsolete.txt",
                        call.text,
                    )
                    assertEquals(status, call.status)
                    assertEquals(before, part.toString())
                }
            }
        }
    }

    @Test
    fun patchMetadataListsFilesEvenWithoutDiffBodiesAndDeduplicatesHeaders() {
        val part =
            JSONObject(
                """{"name":"patch","state":{"metadata":{"files":[
            {"file":"src/main.rs"},{"path":"notes.txt"},{"filePath":"other.rs"},{"file":"src/main.rs"}
        ]},"input":{"patchText":"*** Update File: src/main.rs\n*** Add File: new.txt\n"}}}"""
            )
        assertEquals(
            "patch src/main.rs, notes.txt, other.rs, new.txt",
            CompactToolCall.from(part, "unnamed").text,
        )
        assertNull(PatchToolPaths.summary(JSONObject(), "*** Begin Patch\n"))
        assertEquals(
            "patch",
            CompactToolCall.from(JSONObject("""{"name":"patch","state":{"input":{}}}"""), "unnamed")
                .text,
        )
    }

    @Test
    fun instructionsUseOneLineAndResolveFullOriginalContent() {
        for ((role, title) in
            listOf(
                "system" to "Instructions updated: core/mcp-guidance",
                "skill" to "Loaded crates/factory-gui/AGENTS.md",
                "synthetic" to "Instructions from: /repo/AGENTS.md",
            )) {
            val text = "$title\n\n" + "Original rules\n".repeat(90) + "last rule"
            val message = JSONObject().put("type", role).put("text", text)
            if (role != "synthetic") message.put("name", title)
            val activity =
                requireNotNull(OpenCodeTranscript.ToolKey("message", -1, "").resolve(message))
            val call = CompactToolCall.from(activity, "unnamed")
            assertEquals(title, call.text)
            assertEquals("completed", call.status)
            assertFalse(call.text.contains('\n'))
            assertSame(message, activity.value)
            val full = ToolCardProjection.from(activity, false) { "label:$it" }
            assertFalse(full.cut)
            assertEquals(text, full.lines.last().text)
        }
        assertNull(
            CompactToolCall.instructionActivity(
                JSONObject().put("type", "user").put("text", "Instructions from: my message"),
                "user",
            )
        )
    }

    @Test
    fun listUsesOnlyNameAndPrimaryInputForEveryStatus() {
        for (status in listOf("pending", "streaming", "running", "completed", "error")) {
            val part =
                JSONObject(
                    """{"name":"shell","state":{"input":{"command":"echo  first\n  second","description":"not primary"},"output":"secret output","error":"secret error"}}"""
                )
            part.getJSONObject("state").put("status", status)
            val before = part.toString()
            val call = CompactToolCall.from(part, "unnamed")
            assertEquals("shell echo first second", call.text)
            assertEquals(status, call.status)
            assertEquals(before, part.toString())
        }
    }

    @Test
    fun pathsPatternsAndRawStreamingInputHaveConsistentPrecedence() {
        fun input(name: String, raw: Any) =
            CompactToolCall.from(
                    JSONObject().put("name", name).put("state", JSONObject().put("input", raw)),
                    "unnamed",
                )
                .input
        assertEquals(
            "file.kt",
            input("read", JSONObject("""{"file_path":"file.kt","description":"not primary"}""")),
        )
        assertEquals("needle", input("grep", JSONObject("""{"pattern":"needle","path":""}""")))
        assertEquals("", input("shell", """{"command":"partial"""))
        assertEquals("raw input", input("custom", "raw\ninput"))
    }

    @Test
    fun fullDialogProjectionStillContainsCompleteParametersOutputAndErrors() {
        val tail = "output\n".repeat(80) + "last output"
        val part =
            JSONObject(
                """{"name":"shell","state":{"status":"error","input":{"command":"echo hi","extra":"full parameter"},"error":"full error"}}"""
            )
        part.getJSONObject("state").put("output", tail)
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "key", null)
        val full = ToolCardProjection.from(activity, false) { "label:$it" }
        assertFalse(full.cut)
        assertTrue(full.lines.any { it.text.contains("full parameter") })
        assertEquals(tail, full.lines.single { it.key == "output" }.text)
        assertEquals("full error", full.lines.single { it.key == "error" }.text)
    }
}
