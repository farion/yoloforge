package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class AutomationPreviewTest {
    @Test
    fun onlyTheLastStatusSeparatorIsSplitAndLiteralOutputRemainsUnchanged() {
        val result =
            AutomationPreview.from(
                "Factory · Git · Erfolgreich",
                "  **literal**\nzweite Zeile  ",
                true,
            )
        assertEquals("Factory · Git", result.heading)
        assertEquals("Erfolgreich", result.status)
        assertEquals("  **literal**\nzweite Zeile  ", result.preview)
        assertFalse(result.cut)
    }

    @Test
    fun nonStatusHeadingsKeepAllSeparatorsAndEmptyOutput() {
        val result = AutomationPreview.from("Factory · Auftrag · Details", "", false)
        assertEquals("Factory · Auftrag · Details", result.heading)
        assertNull(result.status)
        assertEquals("", result.preview)
        assertFalse(result.cut)
    }

    @Test
    fun boundedPreviewRequiresFullOutputRatherThanLosingTheOriginal() {
        val original = (1..2000).joinToString("\n") { "output line $it" }
        val result = AutomationPreview.from("Factory", original, true)
        assertTrue(result.cut)
        assertTrue(result.preview.length < original.length)
        assertTrue(original.endsWith("output line 2000"))
        assertNull(result.status)
    }
}
