package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class TranscriptLiteralXmlTest {
    @Test
    fun envelopesStayLiteralBetweenMarkdownParagraphs() {
        val xml =
            "<mcp_instructions><server name=\"mcp\">\n    Credit **budget**\n\n    [file](a.png)\n</server>\n</mcp_instructions>"
        val shell =
            "<background-result kind=\"shell\" command=\"echo \">\"\">\n_a_ *b*\nExit code: 1\n</background-result>"
        val source = "Before\n$xml\n**After**\n$shell\nDone"
        assertEquals(
            listOf(xml, shell),
            TranscriptLiteralXml.ranges(source).map { source.substring(it) },
        )
        val blocks = TranscriptMarkdown.parse(source).blocks
        for (text in listOf(xml, shell)) {
            assertTrue(
                blocks.contains(TranscriptDocument.Prose(listOf(TranscriptDocument.Inline(text))))
            )
        }
        assertTrue(
            blocks
                .filterIsInstance<TranscriptDocument.Prose>()
                .flatMap { it.lines }
                .any { it.text == "After" && it.style == TranscriptDocument.Style.BOLD }
        )
    }

    @Test
    fun streamedEnvelopesAndFencedExamples() {
        val partial = "<background-result kind=\"shell\">\npartial"
        assertEquals(listOf(partial.indices), TranscriptLiteralXml.ranges(partial))
        assertTrue(TranscriptLiteralXml.ranges("```xml\n$partial\n```").isEmpty())
        assertTrue(TranscriptLiteralXml.ranges("Use <server> inline").isEmpty())
        assertTrue(
            TranscriptMarkdown.parse("```xml\n$partial\n```").blocks.single()
                is TranscriptDocument.Code
        )
    }
}
