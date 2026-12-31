package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryPolicyTest {
    @Test
    fun liveEventGapReplacesBothTailsFromOneCompleteDocument() {
        ArchiveHttpFixture().use { http ->
            val context = "/v1/desktop/intents/demo/context"
            val complete = "$context?complete=true"
            http.reply("/v1/tasks/demo/inputs", json = """{"entries":[]}""")
            http.reply("/v1/tasks/demo/history", json = """{"next_before":100,"entries":[]}""")
            http.reply(
                complete,
                json =
                    """
                        {"context":{"intent":{"id":"demo"}},"payload":{"id":"demo"},
                         "inputs":{"entries":[{"sequence":3}]},"history":{"entries":[{"sequence":42}]}}
                    """
                        .trimIndent(),
            )
            val read = http.client.intentHistoryRead("demo", false, 2, 34)
            assertEquals(3, read.inputs.getJSONArray("entries").getJSONObject(0).getInt("sequence"))
            assertEquals(
                42,
                read.events.getJSONArray("entries").getJSONObject(0).getInt("sequence"),
            )
            assertEquals(1, http.count(complete))
            assertEquals(0, http.count(context))
            assertEquals(0, http.count("/v1/tasks/demo/history?before=100"))
        }
    }

    @Test
    fun supplementsKeepImageDataForTheNormalThumbnailRenderer() {
        val input =
            JSONObject(
                """{"images":[{"name":"clipboard.png","mime":"image/png","data":"aW1hZ2U="}],
            "attachments":["notes.txt"]}"""
            )
        val content = IntentHistoryProjection.inputContent(input)
        assertEquals(1, content.images.size)
        assertEquals("clipboard.png", content.images.single().name)
        assertEquals(listOf("notes.txt"), content.files)
        assertEquals(
            SubmittedPromptContent.create(
                IntentFlow.records(input.getJSONArray("images")),
                listOf("notes.txt"),
                null,
                null,
            ),
            content,
        )
        assertTrue(
            IntentHistoryProjection.inputContent(JSONObject("""{"attachments":["old.png"]}"""))
                .images
                .isEmpty()
        )
    }

    @Test
    fun bothClientsUseTheSamePhaseLocks() {
        val stream =
            requireNotNull(javaClass.classLoader!!.getResourceAsStream("intent-prompt-modes.tsv"))
        stream.bufferedReader().useLines { lines ->
            lines
                .filter { it.isNotBlank() && !it.startsWith("#") }
                .forEach { line ->
                    val (code, expected) = line.split('\t')
                    assertEquals(
                        code,
                        expected,
                        IntentHistoryPolicy.mode(IntentState.parse(code)).name.lowercase(),
                    )
                }
        }
    }

    @Test
    fun receiptsStayQueuedUntilDeliveryAndOnlyCompleteAfterTheAgentStep() {
        val input = JSONObject().put("accepted_unix_ms", 1)
        assertEquals(IntentHistoryPolicy.InputState.QUEUED, IntentHistoryPolicy.inputState(input))
        input.put("delivered_unix_ms", 2)
        assertEquals(
            IntentHistoryPolicy.InputState.DELIVERED,
            IntentHistoryPolicy.inputState(input),
        )
        input.put("processed_unix_ms", 3)
        assertEquals(
            IntentHistoryPolicy.InputState.PROCESSED,
            IntentHistoryPolicy.inputState(input),
        )
    }

    @Test
    fun inputPathsUseTheIntentIdentityWithoutDependingOnANativeSession() {
        assertTrue(sessionPromptPath("/v1/tasks/intent/inputs"))
    }

    @Test
    fun nativePasteAndFileSelectionShareTheVisibleUnblockedComposerTarget() {
        val path = "/v1/tasks/intent/inputs"
        for (mode in IntentHistoryPolicy.Mode.entries) {
            val blocked = if (mode == IntentHistoryPolicy.Mode.LOCKED) "Review läuft" else null
            val ui =
                IntentHistoryPolicy.composer(
                    ComposerUiState(attachBlocked = blocked),
                    mode,
                    blocked,
                )
            assertEquals(
                mode != IntentHistoryPolicy.Mode.LOCKED,
                ComposerPolicy.normalAttachmentTarget(path, ui, true),
            )
            assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui, false))
        }
    }
}
