package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ToolCardProjectionTest {
    private fun tool(name: String, state: JSONObject) =
        JSONObject().put("type", "tool").put("name", name).put("state", state)

    private fun project(part: JSONObject, limited: Boolean = false): ToolCardState =
        ToolCardProjection.from(
            OpenCodeTranscript.Activity("tool", part, "", null, "key", null),
            limited,
        ) {
            "label:$it"
        }

    @Test
    fun nativeFileReadIsRecognizedOnlyForReadToolsAndKeepsSourceExactly() {
        val source = "Read file source.kt, lines 7-8\r\n7: value\r\n8: end"
        for (name in listOf("read", "read_file", "shell", "unknown")) {
            val part = tool(name, JSONObject().put("status", "completed").put("output", source))
            val original = part.toString()
            val state = project(part)
            assertEquals(source, state.lines.single { it.code != null }.text)
            assertEquals(name == "read" || name == "read_file", state.lines.any { it.fileRead })
            assertEquals(original, part.toString())
        }
    }

    @Test
    fun inputKeysErrorsContentArraysAndTruncationNoticeRemainVisible() {
        val part =
            tool(
                "custom",
                JSONObject()
                    .put("status", "error")
                    .put(
                        "input",
                        JSONObject()
                            .put("path", "file.kt")
                            .put("extra", JSONObject().put("new", true)),
                    )
                    .put("content", JSONArray().put(JSONObject().put("text", "raw output")).put(42))
                    .put("error", "native error")
                    .put("metadata", JSONObject().put("truncated", true)),
            )
        val lines = project(part).lines
        assertTrue(lines.first().text.contains("file.kt"))
        assertTrue(
            lines.any { it.text.contains("\"extra\":") && it.text.contains("\"new\": true") }
        )
        assertTrue(lines.any { it.text == "raw output\n42" })
        assertEquals(FactoryStyle.RED, lines.single { it.text == "native error" }.color)
        assertTrue(lines.any { it.color == FactoryStyle.AMBER })
    }

    @Test
    fun genericJsonIsIndentedHighlightedAndDoesNotMutateCapturedData() {
        val raw = """{"runners":[{"name":"Laptop","online":true,"count":42}]}"""
        for (output in
            listOf<Any>(
                raw,
                JSONObject(raw),
                JSONArray().put(JSONObject().put("type", "text").put("text", raw)),
            )) {
            val part =
                tool(
                    "factory_list_runners",
                    JSONObject()
                        .put("status", "completed")
                        .put("input", JSONObject().put("filter", JSONArray().put("online")))
                        .put("output", output),
                )
            val original = part.toString()
            val lines = project(part).lines
            val rendered = lines.single { it.key == "output" }
            assertTrue(rendered.text.contains("\n  \"runners\":"))
            assertEquals(JSONObject(raw).toString(), JSONObject(rendered.text).toString())
            val tokens = rendered.code!!.flatMap { it.tokens }
            assertTrue(tokens.any { it.tone == TranscriptCodeLine.Tone.KEYWORD })
            assertTrue(tokens.any { it.tone == TranscriptCodeLine.Tone.STRING })
            assertTrue(tokens.any { it.tone == TranscriptCodeLine.Tone.NUMBER })
            assertTrue(lines.any { it.text.contains("\"filter\":") && it.code != null })
            assertEquals(original, part.toString())
        }
    }

    @Test
    fun fallbackPreservesPlainTextMalformedJsonAndSpecializedOutput() {
        val array = JSONArray("""[{"name":"Laptop"},{"name":"Server"}]""")
        val arrayOutput =
            project(tool("custom", JSONObject().put("output", array))).lines.single {
                it.key == "output"
            }
        assertEquals(array.toString(), JSONArray(arrayOutput.text).toString())
        assertTrue(arrayOutput.code!!.any { it.tokens.isNotEmpty() })
        for (raw in listOf("plain output", """{"unfinished":""", "42 trailing")) {
            val rendered =
                project(tool("custom", JSONObject().put("output", raw))).lines.single {
                    it.key == "output"
                }
            assertEquals(raw, rendered.text)
            assertTrue(rendered.code!!.all { it.tokens.isEmpty() })
        }
        val raw = """{"ok":true}"""
        for (name in listOf("shell", "bash", "read", "read_file")) {
            assertEquals(
                raw,
                project(tool(name, JSONObject().put("output", raw)))
                    .lines
                    .single { it.key == "output" }
                    .text,
            )
        }
    }

    @Test
    fun jsonPrefixIsHighlightedAndTrailingTextRemainsCompleteAndPlain() {
        val raw =
            """{"status":"PENDING","pollAfterSeconds":5,"text":"literal } [ and \"quotes\" 😀"}"""
        for (suffix in
            listOf(
                "\nGeneration submitted. Call openart_creation_wait.",
                " trailing text",
                "\r\nKeep native text 😀\r\n{\"not\":\"another inferred block\"}\r\n",
            )) {
            val captured = raw + suffix
            for (output in
                listOf<Any>(captured, JSONArray().put(JSONObject().put("text", captured)))) {
                val part =
                    tool(
                        "openart_generate_image",
                        JSONObject().put("status", "completed").put("output", output),
                    )
                val original = part.toString()
                val lines = project(part).lines
                val json = lines.single { it.key == "output" }
                assertTrue(json.text.contains("\n  \"status\":"))
                assertEquals(JSONObject(raw).toString(), JSONObject(json.text).toString())
                assertTrue(
                    json.code!!
                        .flatMap { it.tokens }
                        .any { it.tone == TranscriptCodeLine.Tone.NUMBER }
                )
                val text = lines.single { it.key == "output-text-1" }
                assertEquals(suffix, text.text)
                assertTrue(text.code!!.all { it.tokens.isEmpty() })
                assertEquals(original, part.toString())
            }
            for (name in listOf("shell", "bash", "read", "read_file")) {
                assertEquals(
                    captured,
                    project(tool(name, JSONObject().put("output", captured)))
                        .lines
                        .single { it.key == "output" }
                        .text,
                )
            }
        }
        val array = """[{"ok":true}]"""
        val sections = ToolJson.outputSections("$array\nNative tail")
        assertTrue(sections.first().json)
        assertEquals(JSONArray(array).toString(), JSONArray(sections.first().text).toString())
        assertEquals("\nNative tail", sections.last().text)
    }

    @Test
    fun streamingRawShellInputIsNotInventedAsACommandAndEmptyUnknownToolsFallBackToJson() {
        val input = """{"command":"unfinished"""
        val state =
            project(tool("shell", JSONObject().put("status", "streaming").put("input", input)))
        assertFalse(state.lines.first().text.contains(input))
        assertTrue(state.lines.any { it.text == input })
        val unknown = JSONObject().put("type", "tool").put("extension", "keep me")
        assertTrue(project(unknown).lines.any { it.text.contains("keep me") })
    }

    @Test
    fun inputPatchIsNotRepeatedFromMetadataAndRetainsDiffNumbering() {
        val patch = "@@ -7 +8 @@\n-old\n+new"
        val part =
            tool(
                "patch",
                JSONObject()
                    .put("status", "completed")
                    .put("input", JSONObject().put("patchText", patch))
                    .put(
                        "metadata",
                        JSONObject()
                            .put("diff", patch)
                            .put("files", JSONArray().put(JSONObject().put("patch", patch))),
                    ),
            )
        val lines = project(part).lines
        assertEquals(1, lines.count { it.code != null })
        assertEquals("  8  +new", lines.single { it.code != null }.code!!.last().text)
    }

    @Test
    fun onlyPreviewIsBoundedAndTheFullProjectionRetainsItsTailAndUnicode() {
        val output = "x".repeat(4090) + "😀".repeat(100) + "\nlast captured line"
        val part = tool("read", JSONObject().put("status", "completed").put("output", output))
        val preview = project(part, true)
        assertTrue(preview.cut)
        assertFalse(preview.lines.any { it.text.contains("last captured line") })
        assertFalse(
            preview.lines.any { it.text.isNotEmpty() && Character.isHighSurrogate(it.text.last()) }
        )
        val full = project(part)
        assertFalse(full.cut)
        assertEquals(output, full.lines.single { it.code != null }.text)
    }

    @Test
    fun questionAnswerNamesOnlyTheRecordedAnsweringAgent() {
        for (agent in listOf(null, "", "Orchestrator")) {
            val part =
                tool(
                    "question",
                    JSONObject()
                        .put("status", "completed")
                        .put(
                            "input",
                            JSONObject(
                                """{"questions":[{"question":"Which?","options":[{"label":"A"}]}]}"""
                            ),
                        )
                        .put("metadata", JSONObject("""{"answers":[["A"]]}"""))
                        .put("output", "Additional native output"),
                )
            if (agent != null) part.put("factory_answer_agent", agent)
            part.put("factory_answer_reason", "The intent explicitly selects A.")
            val original = part.toString()
            val lines =
                ToolCardProjection.from(
                        OpenCodeTranscript.Activity("tool", part, "", null, "key", null),
                        false,
                    ) {
                        when (it) {
                            R.string.question_answer -> "Antwort"
                            R.string.question_answer_by_agent -> "Antwort (durch %1\$s)"
                            R.string.question_answer_reason -> "Begründung: %1\$s"
                            else -> "label:$it"
                        }
                    }
                    .lines
            val heading = if (agent.isNullOrEmpty()) "Antwort" else "Antwort (durch $agent)"
            assertEquals(1, lines.count { it.text == heading })
            assertTrue(lines.any { it.text == "Additional native output" })
            assertTrue(lines.any { it.text == "A" })
            assertEquals(
                if (agent.isNullOrEmpty()) 0 else 1,
                lines.count { it.text == "Begründung: The intent explicitly selects A." },
            )
            assertEquals(original, part.toString())
        }
    }

    @Test
    fun questionProjectionRetainsOptionsFlagsAnswersAndNoncanonicalOutput() {
        val question =
            JSONObject(
                """{"question":"Which?","header":"Choice","options":[{"label":"A","description":"Details"}],"multiple":true,"custom":false}"""
            )
        val part =
            tool(
                "question",
                JSONObject()
                    .put("status", "completed")
                    .put("input", JSONObject().put("questions", JSONArray().put(question)))
                    .put(
                        "metadata",
                        JSONObject().put("answers", JSONArray().put(JSONArray().put("A"))),
                    )
                    .put("output", "Additional captured output"),
            )
        val lines = project(part).lines
        assertTrue(lines.any { it.text == "Which?" })
        assertTrue(lines.any { it.text == "✓ A" && it.color == FactoryStyle.GREEN })
        assertTrue(lines.any { it.text == "Details" })
        assertTrue(lines.any { it.text == "multiple: true" })
        assertTrue(lines.any { it.text == "custom: false" })
        assertTrue(lines.any { it.text == "A" })
        assertTrue(lines.any { it.text == "Additional captured output" })
        question.put("future", "Never hide this")
        assertTrue(project(part).lines.any { it.text.contains("Never hide this") })
    }
}
