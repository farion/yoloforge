package dev.yoloforge.mobile

import android.text.Spanned
import android.text.style.StyleSpan
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TranscriptPreviewTest {
    @Test
    fun tooltipKeepsTenLinesWhileInlinePreviewStillKeepsThree() {
        val blocks =
            listOf(
                RichTranscriptBlock.Prose(
                    TranscriptMarkdown.styled((0..11).joinToString("\n") { "Line $it" })
                )
            )
        val preview = TranscriptPreview.lines(blocks, 10)
        assertEquals((2..11).map { "Line $it" }, preview.map { it.text.toString() })
        assertEquals(
            (9..11).map { "Line $it" },
            TranscriptPreview.lines(blocks).map { it.text.toString() },
        )
    }

    @Test
    fun lastThreeVisibleLinesKeepTheirSpansAcrossBlocks() {
        val blocks =
            listOf(
                RichTranscriptBlock.Prose(TranscriptMarkdown.styled("older\n**bold**")),
                RichTranscriptBlock.Prose(
                    listOf(TranscriptDocument.Inline("\r\n\u2003\nmiddle\rlast\n"))
                ),
            )
        val preview = TranscriptPreview.lines(blocks)
        assertEquals(listOf("bold", "middle", "last"), preview.map { it.text.toString() })
        val bold = preview.first().text as Spanned
        val span = bold.getSpans(0, bold.length, StyleSpan::class.java).single()
        assertEquals(0, bold.getSpanStart(span))
        assertEquals(4, bold.getSpanEnd(span))
    }
}
