package dev.yoloforge.mobile

import kotlin.test.*

class IntentSubmitModeTest {
    @Test
    fun existingPreferenceNamesRetainTheirDraftAndNextSemantics() {
        val expected =
            listOf(
                Triple("QUEUE", false, false),
                Triple("QUEUE_NEXT", false, true),
                Triple("DRAFT", true, false),
                Triple("DRAFT_NEXT", true, true),
            )
        assertEquals(expected.map { it.first }, IntentSubmitMode.OPTIONS.map { it.name })
        for ((name, draft, next) in expected) {
            val mode = IntentSubmitMode.restore(false, name)
            assertEquals(name, mode.name)
            assertEquals(draft, mode.draft)
            assertEquals(next, mode.next)
        }
    }

    @Test
    fun queuedEditsAlwaysSaveWhileNewIntentsRecoverFromMissingOrUnknownPreferences() {
        for (preference in listOf(null, "", "DRAFT_NEXT", "SAVE", "unknown")) {
            assertEquals(IntentSubmitMode.SAVE, IntentSubmitMode.restore(true, preference))
        }
        assertEquals(IntentSubmitMode.QUEUE, IntentSubmitMode.restore(false, null))
        assertEquals(IntentSubmitMode.QUEUE, IntentSubmitMode.restore(false, "unknown"))
        assertEquals(IntentSubmitMode.QUEUE, IntentSubmitMode.restore(false, "SAVE"))
        assertFalse(IntentSubmitMode.SAVE.draft)
        assertFalse(IntentSubmitMode.SAVE.next)
    }
}
