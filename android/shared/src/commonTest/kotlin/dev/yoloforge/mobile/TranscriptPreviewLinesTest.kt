package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class TranscriptPreviewLinesTest {
    @Test
    fun tooltipBudgetKeepsTenNonblankLinesAcrossBlocks() {
        val lines = ArrayDeque<String>()
        lines.prependTranscriptLines("last\n", 10) { content, _ -> content.toString() }
        lines.prependTranscriptLines((0..11).joinToString("\n\n") { "Line $it" }, 10) { content, _
            ->
            content.toString()
        }
        assertEquals((3..11).map { "Line $it" } + "last", lines.toList())
    }

    @Test
    fun lastVisibleLinesShareOneBudgetWithoutMovingActivityPastBlankLines() {
        val lines = ArrayDeque<Pair<String, Boolean>>()
        for (text in listOf("\r\nlast\n", "first\r\u2003\n\u00a0", "older")) {
            lines.prependTranscriptLines(text) { content, first -> content.toString() to first }
        }
        assertEquals(listOf("first" to true, "\u00a0" to false, "last" to false), lines.toList())
    }
}
