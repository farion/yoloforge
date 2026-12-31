package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class McpToolNameTest {
    @Test
    fun onlyManagedNamespacesAreRemovedFromLabels() {
        for ((name, expected) in
            listOf(
                "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-2_openart_generate_image" to
                    "openart_generate_image",
                "yfr-other-12_openart_creation_wait" to "openart_creation_wait",
                "yf-local-server-012345abcdef_tool_with_underscores" to "tool_with_underscores",
                "yfr-other-2_shell" to "shell",
                "patch" to "patch",
                "openart_generate_image" to "openart_generate_image",
                "other_server_tool" to "other_server_tool",
                "yfr-server-x_tool" to "yfr-server-x_tool",
                "yfr--2_tool" to "yfr--2_tool",
                "yfr-server-2_" to "yfr-server-2_",
                "yf-server-123_tool" to "yf-server-123_tool",
                "yf-server-gggggggggggg_tool" to "yf-server-gggggggggggg_tool",
            )) assertEquals(name, expected, TranscriptToolHeading.displayName(name))
    }

    @Test
    fun listLabelsAreReadableWhileDetailsAndSelectionKeepFullIdentity() {
        for (field in listOf("name", "tool")) {
            for (server in
                listOf("yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-2", "yf-local-012345abcdef")) {
                for (name in listOf("openart_generate_image", "openart_creation_wait", "shell")) {
                    val full = "${server}_$name"
                    val part =
                        JSONObject()
                            .put("type", "tool")
                            .put("callId", "call")
                            .put(field, full)
                            .put(
                                "state",
                                JSONObject()
                                    .put("status", "completed")
                                    .put("input", JSONObject().put("query", "image"))
                                    .put("output", "complete output"),
                            )
                    val original = part.toString()
                    val message =
                        JSONObject()
                            .put("type", "assistant")
                            .put("content", org.json.JSONArray().put(part))
                    val activity =
                        requireNotNull(
                            OpenCodeTranscript.ToolKey("message", 0, "call").resolve(message)
                        )
                    assertEquals("$name image", CompactToolCall.from(activity, "unnamed").text)
                    assertSame(part, activity.value)
                    val details = ToolCardProjection.from(activity, false) { "label:$it" }
                    assertTrue(details.lines.first().text.contains(full))
                    assertEquals(full, TranscriptToolHeading.name(part))
                    assertFalse(TranscriptToolHeading.shell(full))
                    assertEquals(original, part.toString())
                }
            }
        }
    }
}
