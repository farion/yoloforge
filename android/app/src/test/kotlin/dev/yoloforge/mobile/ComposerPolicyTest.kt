package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ComposerPolicyTest {
    @Test
    fun enterSubmitsOnlyOnInitialKeyDownAndConsumesTheMatchingKeyUpAndRepeats() {
        assertEquals(ComposerPolicy.KeyResult(true, "queue"), key())
        assertEquals(ComposerPolicy.KeyResult(true), key(down = false))
        assertEquals(ComposerPolicy.KeyResult(true), key(repeat = 1))
    }

    @Test
    fun shiftEnterAndUnrelatedShortcutsRemainAvailableToTheTextEditor() {
        assertEquals(ComposerPolicy.KeyResult(false), key(shift = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(meta = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(alt = true))
        assertEquals(ComposerPolicy.KeyResult(false), ComposerPolicy.key(false, false, false, false, false, true, 0, false))
    }

    @Test
    fun deliveryShortcutsNeverChangeQuestionAnswerSemantics() {
        assertEquals(ComposerPolicy.KeyResult(true, "steer"), key(ctrl = true))
        assertEquals(ComposerPolicy.KeyResult(true, "interrupt"), key(ctrl = true, alt = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(ctrl = true, answering = true))
        assertEquals(ComposerPolicy.KeyResult(false), key(ctrl = true, alt = true, answering = true))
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
        ctrl: Boolean = false, alt: Boolean = false, shift: Boolean = false, meta: Boolean = false,
        down: Boolean = true, repeat: Int = 0, answering: Boolean = false,
    ) = ComposerPolicy.key(true, ctrl, alt, shift, meta, down, repeat, answering)
}
