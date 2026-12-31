package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class TranscriptPreviewLinesTest {
    @Test
    fun lastVisibleLinesShareOneBudgetWithoutMovingActivityPastBlankLines() {
        val lines = ArrayDeque<Pair<String, Boolean>>()
        for (text in listOf("\r\nlast\n", "first\r\u2003\n\u00a0", "older")) {
            lines.prependTranscriptLines(text) { content, first -> content.toString() to first }
        }
        assertEquals(listOf("first" to true, "\u00a0" to false, "last" to false), lines.toList())
    }
}
