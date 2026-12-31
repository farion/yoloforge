package dev.yoloforge.mobile

import kotlin.test.*

class ComposerPolicyTest {
    @Test
    fun unicodeWhitespaceAloneDoesNotSubmitButAttachmentsAreSufficient() {
        val whitespace = "\t\n\u00a0\u2003"
        assertEquals(
            "Text oder Anhang erforderlich",
            ComposerPolicy.promptError(whitespace, emptyList<String>(), emptyList<String>()),
        )
        assertNull(ComposerPolicy.promptError(whitespace, listOf("image"), emptyList<String>()))
        assertNull(ComposerPolicy.promptError("", emptyList<String>(), listOf("file")))
        assertNull(ComposerPolicy.promptError(" Text ", emptyList<String>(), emptyList<String>()))
    }

    @Test
    fun enterSubmitsOnlyOnInitialKeyDownAndConsumesTheMatchingKeyUpAndRepeats() {
        assertEquals(ComposerPolicy.KeyResult(true, "queue"), key())
        assertEquals(ComposerPolicy.KeyResult(true), key(down = false))
        assertEquals(ComposerPolicy.KeyResult(true), key(repeat = 1))
    }

    @Test
    fun shiftEnterInsertsExactlyOneNewlineWithoutSubmitting() {
        assertEquals(ComposerPolicy.KeyResult(true, newline = true), key(shift = true))
        assertEquals(ComposerPolicy.KeyResult(true), key(shift = true, down = false))
        assertEquals(ComposerPolicy.KeyResult(true), key(shift = true, repeat = 1))
        assertEquals(
            ComposerPolicy.KeyResult(true, newline = true),
            key(shift = true, answering = true),
        )
    }

    @Test
    fun unrelatedShortcutsRemainAvailableToTheTextEditor() {
        assertEquals(ComposerPolicy.KeyResult(false), key(shift = true, ctrl = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(shift = true, alt = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(shift = true, meta = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(meta = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(alt = true))
        assertEquals(
            ComposerPolicy.KeyResult(false),
            ComposerPolicy.key(false, false, false, false, false, true, 0, false),
        )
    }

    @Test
    fun multilineFormsKeepPlainEnterWithTheEditorButStillHandleShiftEnter() {
        assertEquals(ComposerPolicy.KeyResult(false), key(submitOnEnter = false))
        assertEquals(ComposerPolicy.KeyResult(false), key(ctrl = true, submitOnEnter = false))
        assertEquals(
            ComposerPolicy.KeyResult(true, newline = true),
            key(shift = true, submitOnEnter = false),
        )
        assertEquals(
            ComposerPolicy.KeyResult(true),
            key(shift = true, down = false, submitOnEnter = false),
        )
    }

    @Test
    fun deliveryShortcutsNeverChangeQuestionAnswerSemantics() {
        assertEquals(ComposerPolicy.KeyResult(true, "steer"), key(ctrl = true))
        assertEquals(ComposerPolicy.KeyResult(true, "interrupt"), key(ctrl = true, alt = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(ctrl = true, answering = true))
        assertEquals(
            ComposerPolicy.KeyResult(false),
            key(ctrl = true, alt = true, answering = true),
        )
        assertEquals(ComposerPolicy.KeyResult(true, "queue"), key(answering = true))
    }

    @Test
    fun onlyAllImageUriClipboardItemsAreConsumedAndMixedTextUsesStandardPaste() {
        assertTrue(ComposerPolicy.acceptsImages(true, listOf(true, true)))
        assertFalse(ComposerPolicy.acceptsImages(false, listOf(true)))
        assertFalse(ComposerPolicy.acceptsImages(true, listOf(true, false)))
        assertFalse(ComposerPolicy.acceptsImages(true, emptyList()))
    }

    private fun key(
        ctrl: Boolean = false,
        alt: Boolean = false,
        shift: Boolean = false,
        meta: Boolean = false,
        down: Boolean = true,
        repeat: Int = 0,
        answering: Boolean = false,
        submitOnEnter: Boolean = true,
    ) = ComposerPolicy.key(true, ctrl, alt, shift, meta, down, repeat, answering, submitOnEnter)

    @Test
    fun attachmentsRequireAVisibleEditableUnblockedPrompt() {
        val path = "/v1/tasks/intent/inputs"
        val ui = ComposerUiState()
        assertFalse(ComposerPolicy.normalAttachmentTarget(null, ui, true))
        assertFalse(
            ComposerPolicy.normalAttachmentTarget(path, ui.copy(attachBlocked = "Sending"), true)
        )
        assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui.copy(editable = false), true))
        assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui.copy(answering = true), true))
        assertTrue(ComposerPolicy.normalAttachmentTarget(path, ui, true))
        assertFalse(ComposerPolicy.normalAttachmentTarget(path, ui, false))
    }
}
