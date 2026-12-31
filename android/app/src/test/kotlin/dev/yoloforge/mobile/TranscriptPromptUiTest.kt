package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptPromptUiTest {
    @Test
    fun factoryPurposeDescribesTheActualRequestAndRetainsTheOriginalInstructions() {
        val conflict =
            "Resolve the Git conflict for this Factory integration in the isolated worktree.\nPinned refs."
        val prompt =
            TranscriptPromptUi.create("", conflict, true, FactoryStyle.PETROL, null, "merger")
        assertEquals(R.string.factory_purpose_conflict, prompt.purpose)
        assertEquals(conflict, prompt.instructions)
        assertEquals(listOf(conflict), TranscriptRichTextProjection.textBlocks(prompt.factoryCode))
        assertEquals(
            R.string.factory_purpose_conflict,
            TranscriptPromptUi.purpose(
                "merger",
                "Resolve the Git conflict in this project's existing Merger working copy.",
            ),
        )
        assertEquals(
            R.string.factory_purpose_repair,
            TranscriptPromptUi.purpose(
                "merger",
                "This is automatic maintenance, not a\nuser conversation.",
            ),
        )
        assertEquals(
            R.string.factory_purpose_merge,
            TranscriptPromptUi.purpose("merger", "Other instructions"),
        )
        assertEquals(
            R.string.factory_purpose_review,
            TranscriptPromptUi.purpose("reviewer", "Review"),
        )
        assertEquals(0, TranscriptPromptUi.purpose("custom", conflict))
    }

    @Test
    fun plainTextKeepsUnicodeAndExistingLeadingAndTrailingSpacing() {
        val source = "  Original\u00a0🙂\n\n  Zweite Zeile"
        val plain = TranscriptPromptUi.create(source, "", false, FactoryStyle.BLUE, null)
        assertFalse(plain.markdown)
        assertEquals(source, plain.literal)
        assertEquals(source, plain.text)
        assertEquals(FactoryStyle.CELL, plain.background)
        assertEquals(FactoryStyle.BLUE, plain.marker)
    }

    @Test
    fun factoryInstructionsStaySeparateAndDoNotModifyTheVisibleUserText() {
        val prompt =
            TranscriptPromptUi.create(
                "Original",
                "\nFactory instructions\n",
                true,
                FactoryStyle.PETROL,
                null,
            )
        assertEquals("Original", prompt.literal)
        assertEquals(FactoryStyle.FACTORY_BACKGROUND, prompt.background)
        assertEquals(
            listOf("\nFactory instructions\n"),
            TranscriptRichTextProjection.textBlocks(prompt.factoryCode),
        )
        assertEquals("Original", prompt.text)
    }

    @Test
    fun markdownUsesTheSameRichProjectionAsArchivedAndAssistantContent() {
        val source = "## Ziel\n\n- **Prüfen** mit `cargo test`"
        val prompt = TranscriptPromptUi.create(source, "", false, FactoryStyle.BLUE, null)
        assertTrue(prompt.markdown)
        assertEquals(TranscriptRichTextProjection.markdown(source), prompt.body)
        assertTrue(
            TranscriptRichTextProjection.textBlocks(prompt.body)
                .joinToString("\n")
                .contains("Prüfen mit cargo test")
        )
    }

    @Test
    fun imageOnlySubmissionIsNotEmptyAndRetainsItsSnapshotWithoutMutableInputs() {
        val image = JSONObject().put("name", "Screenshot").put("data", "original")
        val files = mutableListOf("notes.txt")
        val content = SubmittedPromptContent.create(listOf(image), files, null, null)
        image.put("name", "Changed").put("data", "changed")
        files.clear()
        assertEquals(listOf(ComposerAttachment(0, "Screenshot", "original")), content.images)
        assertEquals(listOf("notes.txt"), content.files)
        val prompt = TranscriptPromptUi.create("", "", false, FactoryStyle.MUTED, content)
        assertFalse(prompt.empty)
        assertEquals("", prompt.literal)
        assertTrue(TranscriptPromptUi.create("", "", false, FactoryStyle.BLUE, null).empty)
    }

    @Test
    fun deliveryProjectionKeepsActionOrderAndNeverMutatesRequestOrOperationIds() {
        for (actual in
            listOf(
                "queue",
                "preparing",
                "steer",
                "interrupting",
                "delivered",
                "cancelled",
                "future",
            )) {
            val delivery =
                JSONObject()
                    .put("actual", actual)
                    .put("prompt_request_id", "request-original")
                    .put("operation_id", "operation-original")
                    .put("command_id", "command-original")
            val before = delivery.toString()
            val content =
                SubmittedPromptContent.create(emptyList(), emptyList(), delivery, "offline")
            assertEquals(
                PromptDelivery.actions(actual),
                requireNotNull(content.delivery).actions.map { it.wire },
            )
            assertEquals("offline", content.delivery.blocked)
            assertEquals(before, delivery.toString())
        }
    }

    @Test
    fun pendingAndPreparingDeliveryKeepTheExistingOperationIdentityRule() {
        val delivery =
            JSONObject()
                .put("actual", "preparing")
                .put("pending", true)
                .put("prompt_request_id", "request")
                .put("operation_id", "request")
        assertFalse(
            requireNotNull(
                    SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null).delivery
                )
                .pending
        )
        delivery.put("operation_id", "other")
        assertTrue(
            requireNotNull(
                    SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null).delivery
                )
                .pending
        )
        delivery.put("actual", "queue").put("pending", false)
        assertFalse(
            requireNotNull(
                    SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null).delivery
                )
                .pending
        )
        delivery.put("pending", true)
        assertTrue(
            requireNotNull(
                    SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null).delivery
                )
                .pending
        )
    }

    @Test
    fun intentInputNeverOffersAfterCompletionAndPreparingShowsTheRequestedBoundary() {
        val delivery =
            JSONObject()
                .put("actual", "preparing")
                .put("requested", "steer")
                .put("prompt_request_id", "request")
                .put("operation_id", "request")
        val preparing =
            requireNotNull(
                SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null, true)
                    .delivery
            )
        assertEquals(R.string.prompt_mode_steer, preparing.mode)
        delivery.put("actual", "steer")
        val intent =
            requireNotNull(
                SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null, true)
                    .delivery
            )
        assertFalse(intent.actions.contains(SubmittedDeliveryAction.QUEUE))
        val chat =
            requireNotNull(
                SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null).delivery
            )
        assertTrue(chat.actions.contains(SubmittedDeliveryAction.QUEUE))
    }

    @Test
    fun deliveryErrorsRemainVisibleEvenWhenNoFurtherActionsAreAllowed() {
        val delivery =
            JSONObject().put("actual", "delivered").put("error", "Original error\nDetails")
        val state =
            requireNotNull(
                SubmittedPromptContent.create(emptyList(), emptyList(), delivery, null).delivery
            )
        assertTrue(state.actions.isEmpty())
        assertEquals("Original error\nDetails", state.error)
    }
}
