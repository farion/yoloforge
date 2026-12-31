package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptSubagentResultTest {
    @Test
    fun startProjectsTransportMetadataWithoutXmlGuidance() {
        val output =
            "sessionID: ses_123456\nThe subagent is working in the background (sessionID: ses_123456). You will receive a\n<background-result kind=\"subagent\"> message when it goes idle."
        val part =
            JSONObject()
                .put(
                    "input",
                    """{"description":"bla blupp","prompt":"Keep <custom>literal</custom>"}""",
                )
        assertEquals("ses_123456", TranscriptSubagentResult.startSession(part, output))
        assertEquals("ses_123456", TranscriptSubagentResult.startOutput(output))
        assertEquals(
            "Subagent \"bla blupp\" ses_123456 Start",
            TranscriptSubagentResult.heading("bla blupp", "ses_123456", "Start"),
        )
        assertEquals(
            "Unknown native output",
            TranscriptSubagentResult.startOutput("Unknown native output"),
        )
        val result =
            TranscriptSubagentResult.Result(
                listOf(
                    "description" to "bla blupp",
                    "sessionID" to "ses_123456",
                    "state" to "completed",
                    "extra" to "native",
                ),
                "Answer",
            )
        assertEquals(
            "Subagent \"bla blupp\" ses_123456 Rückmeldung: completed",
            result.heading("Rückmeldung"),
        )
        assertEquals("extra: native", result.extraMetadata)
    }

    @Test
    fun preservesMarkdownAndEveryAttributeAcrossNativeEncodings() {
        val text =
            "<background-result state='completed' kind=\"subagent\" sessionID=\"ses_one\" description=\"Check > build\" extra=\"native\">\n**Seven tests passed**\n\n- `cargo check`\n</background-result>"
        for (role in listOf("synthetic", "user")) for (field in
            listOf("text", "parts", "content")) {
            val message =
                JSONObject()
                    .put("type", role)
                    .put(
                        field,
                        if (field == "text") text
                        else JSONArray().put(JSONObject().put("type", "text").put("text", text)),
                    )
            val original = message.toString()
            val result = requireNotNull(TranscriptSubagentResult.parse(message))
            assertEquals("completed", result.state)
            assertEquals("**Seven tests passed**\n\n- `cargo check`", result.body)
            assertTrue(result.metadata.contains("description: Check > build"))
            assertTrue(result.metadata.contains("extra: native"))
            assertFalse(result.metadata.contains("kind:"))
            assertEquals(original, message.toString())
        }
    }

    @Test
    fun malformedAndUnrelatedResultsRemainLiteral() {
        for (text in
            listOf(
                "<background-result kind='subagent'>partial",
                "<background-result kind='shell'>output</background-result>",
                "<background-result kind='subagent' broken>output</background-result>",
            )) assertNull(
            TranscriptSubagentResult.parse(JSONObject().put("type", "synthetic").put("text", text))
        )
        assertNull(
            TranscriptSubagentResult.parse(
                JSONObject()
                    .put("type", "assistant")
                    .put("text", "<background-result kind='subagent'>example</background-result>")
            )
        )
        val text = "<background-result kind='subagent'>example</background-result>"
        assertEquals(
            "example",
            TranscriptSubagentResult.parse(
                    JSONObject().put("type", "synthetic").put("content", text)
                )
                ?.body,
        )
        assertNull(
            TranscriptSubagentResult.parse(
                JSONObject()
                    .put("type", "synthetic")
                    .put("text", text)
                    .put(
                        "parts",
                        JSONArray()
                            .put(JSONObject().put("type", "text").put("text", "Other content")),
                    )
            )
        )
    }
}
