package dev.yoloforge.mobile

import kotlin.test.*

class ToolPreviewTest {
    @Test
    fun inputAndOutputShareOneBudget() {
        val preview = ToolPreview(true)
        assertEquals("$ tool\nargument", preview.take("$ tool\nargument"))
        val text = "output\n".repeat(18) + "hidden"
        assertEquals("output\n".repeat(17) + "output", preview.take(text))
        assertTrue(preview.cut)
        assertEquals("", preview.take("error"))
        val full = ToolPreview(false)
        assertEquals(text, full.take(text))
        assertFalse(full.cut)
    }

    @Test
    fun exactLimitAndLongUnicodeLine() {
        val exact = ToolPreview(true)
        val text = "line\n".repeat(19) + "last"
        assertEquals(text, exact.take(text))
        assertFalse(exact.cut)
        val unicode = ToolPreview(true)
        val prefix = "x".repeat(4095)
        assertEquals(prefix, unicode.take(prefix + "🙂"))
        assertTrue(unicode.cut)
    }

    @Test
    fun preservesCompletePairsAndTrimsOnlyTheBoundaryLineEnding() {
        val exact = "x".repeat(4094) + "😀"
        val preview = ToolPreview(true)
        assertEquals(exact, preview.take(exact))
        assertFalse(preview.cut)
        assertEquals("", preview.take("more"))
        assertTrue(preview.cut)
        val lines = "text\r\n".repeat(19)
        assertEquals(lines + "last", ToolPreview(true).take(lines + "last\r\nmore"))
    }
}
