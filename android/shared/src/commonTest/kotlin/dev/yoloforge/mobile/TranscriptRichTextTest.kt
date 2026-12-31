package dev.yoloforge.mobile

import androidx.compose.ui.text.LinkAnnotation
import kotlin.test.*

class TranscriptRichTextTest {
    @Test
    fun nativeTextAndSelectionKeepUnknownContentAndTableOrder() {
        val raw = "  <future>🙂\t&\u00a0?\n\nend  "
        val runs = listOf(TranscriptDocument.Inline(raw))
        val label = listOf(TranscriptDocument.Inline("Key"))
        val blocks =
            listOf(
                RichTranscriptBlock.Prose(runs),
                RichTranscriptBlock.TableRow(listOf(label to runs)),
                RichTranscriptBlock.Code(TranscriptCode.project(raw, "", false), 0, false),
            )
        assertEquals(listOf(raw, "Key: $raw", raw), TranscriptRichTextProjection.textBlocks(blocks))
        assertEquals(raw, transcriptAnnotatedText(runs, false) { fail() }.text)
    }

    @Test
    fun onlyEnabledTargetsReceiveClickableRangesAndDispatchOnClick() {
        val runs = TranscriptMarkdown.styled("[File](docs/a%20b.md#L4) [Web](https://example.com)")
        val calls = mutableListOf<String>()
        for (local in listOf(false, true)) {
            val text = transcriptAnnotatedText(runs, local) { calls.add(it) }
            assertEquals("File Web", text.text)
            val links = text.getLinkAnnotations(0, text.length)
            assertEquals(if (local) 2 else 1, links.size)
            assertTrue(calls.isEmpty())
            for (range in links) {
                val link = range.item as LinkAnnotation.Clickable
                requireNotNull(link.linkInteractionListener).onClick(link)
            }
            val web = "https://example.com"
            assertEquals(if (local) listOf("docs/a%20b.md#L4", web) else listOf(web), calls)
            calls.clear()
        }
    }

    @Test
    fun noticeSummaryCollapsesWhitespaceButPreservesUnknownFields() {
        val error = TranscriptNoticeContent("Error", "  <new>\n\t🙂  429 ", FactoryColors.RED)
        assertEquals("Error · <new> 🙂 429", error.summary)
        assertEquals(
            "Interrupted",
            TranscriptNoticeContent("Interrupted", null, FactoryColors.MUTED).summary,
        )
    }
}
