package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryPolicyTest {
    @Test fun supplementsKeepImageDataForTheNormalThumbnailRenderer() {
        val input = JSONObject("""{"images":[{"name":"clipboard.png","mime":"image/png","data":"aW1hZ2U="}],
            "attachments":["notes.txt"]}""")
        val content = IntentHistoryProjection.inputContent(input)
        assertEquals(1, content.images.size)
        assertEquals("clipboard.png", content.images.single().name)
        assertEquals(listOf("notes.txt"), content.files)
        assertEquals(SubmittedPromptContent.create(IntentFlow.records(input.getJSONArray("images")),
            listOf("notes.txt"), null, null), content)
        assertTrue(IntentHistoryProjection.inputContent(JSONObject("""{"attachments":["old.png"]}""")).images.isEmpty())
    }
    @Test fun bothClientsUseTheSamePhaseLocks() {
        val stream = requireNotNull(javaClass.classLoader!!.getResourceAsStream("intent-prompt-modes.tsv"))
        stream.bufferedReader().useLines { lines ->
            lines.filter { it.isNotBlank() && !it.startsWith("#") }.forEach { line ->
                val (code, expected) = line.split('\t')
                assertEquals(code, expected, IntentHistoryPolicy.mode(IntentState.parse(code)).name.lowercase())
            }
        }
    }
    @Test fun receiptsStayQueuedUntilDeliveryAndOnlyCompleteAfterTheAgentStep() {
        val input = JSONObject().put("accepted_unix_ms", 1)
        assertEquals(IntentHistoryPolicy.InputState.QUEUED, IntentHistoryPolicy.inputState(input))
        input.put("delivered_unix_ms", 2)
        assertEquals(IntentHistoryPolicy.InputState.DELIVERED, IntentHistoryPolicy.inputState(input))
        input.put("processed_unix_ms", 3)
        assertEquals(IntentHistoryPolicy.InputState.PROCESSED, IntentHistoryPolicy.inputState(input))
    }
    @Test fun tailRefreshAndRepeatedPagesPreserveTheRemainingCursorFrontiers() {
        val cursors = IntentHistoryCursors()
        cursors.observe(0, 10, 10L..34L)
        cursors.observe(0, 10, 10L..34L)
        assertEquals(10L, cursors.next())
        cursors.observe(10, 5, 5L..9L)
        cursors.observe(0, 100, 100L..124L)
        assertEquals(100L, cursors.next())
        cursors.observe(100, 30, 30L..99L)
        assertEquals(5L, cursors.next())
        cursors.observe(5, 0, 1L..4L)
        cursors.observe(0, 100, 100L..124L)
        assertEquals(0L, cursors.next())
    }
    @Test fun inputPathsUseTheIntentIdentityWithoutDependingOnANativeSession() {
        for (delivery in listOf("queue", "steer", "interrupt")) {
            assertEquals("/v1/tasks/intent/inputs", PromptDelivery.target("/v1/tasks/intent/inputs", delivery))
        }
        assertTrue(sessionPromptPath("/v1/tasks/intent/inputs"))
    }

    @Test fun phaseChangesNeverDisableDraftEditingAndOnlyImplementerOffersDeliveryActions() {
        val base = ComposerUiState(deliveryMenu = true)
        for (mode in IntentHistoryPolicy.Mode.entries) {
            val blocked = if (mode == IntentHistoryPolicy.Mode.LOCKED) "Review läuft" else null
            val ui = IntentHistoryPolicy.composer(base, mode, blocked)
            assertTrue(mode.name, ui.editable)
            assertEquals(mode.label, ui.sendLabel)
            assertEquals(mode == IntentHistoryPolicy.Mode.INTERJECT, ui.deliveryMenu)
            assertEquals(blocked, ui.blocked)
            if (mode in listOf(IntentHistoryPolicy.Mode.SUPPLEMENT, IntentHistoryPolicy.Mode.INTERJECT)) assertEquals("steer", ui.defaultDelivery)
        }
    }

    @Test fun nativePasteAndFileSelectionShareTheVisibleUnblockedComposerTarget() {
        val path = "/v1/tasks/intent/inputs"
        for (mode in IntentHistoryPolicy.Mode.entries) {
            val blocked = if (mode == IntentHistoryPolicy.Mode.LOCKED) "Review läuft" else null
            val ui = IntentHistoryPolicy.composer(ComposerUiState(attachBlocked = blocked), mode, blocked)
            assertEquals(mode != IntentHistoryPolicy.Mode.LOCKED, ComposerPolicy.normalAttachmentTarget(path, ui, true))
            assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui, false))
        }
        val ui = ComposerUiState()
        assertFalse(ComposerPolicy.normalAttachmentTarget(null, ui, true))
        assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui.copy(attachBlocked = "Sending"), true))
        assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui.copy(editable = false), true))
        assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui.copy(answering = true), true))
    }
}
