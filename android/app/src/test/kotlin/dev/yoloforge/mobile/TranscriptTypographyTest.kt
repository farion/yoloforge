package dev.yoloforge.mobile

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import org.junit.Assert.*
import org.junit.Test

class TranscriptTypographyTest {
    @Test
    fun renderedSpansCarryDesktopColorsBackgroundSizesAndNestedEmphasis() {
        val runs =
            TranscriptMarkdown.styled(
                "## Heading\n**bold** *italic* **`code`** [link](https://example.com)"
            )
        val text = transcriptAnnotatedText(runs, false) { fail("Rendering must not open links") }
        fun span(label: String) =
            text.spanStyles
                .single {
                    it.start == text.text.indexOf(label) &&
                        it.end == text.text.indexOf(label) + label.length
                }
                .item
        assertEquals(Color(TranscriptTypography.EMPHASIS), span("bold").color)
        assertEquals(FontWeight.Bold, span("bold").fontWeight)
        assertEquals(FontStyle.Italic, span("italic").fontStyle)
        assertEquals(Color(TranscriptTypography.CODE_BACKGROUND), span("code").background)
        assertEquals(FontWeight.Bold, span("code").fontWeight)
        assertEquals(15.67f.sp, span("Heading").fontSize)
        assertEquals(Color(FactoryStyle.BLUE), span("link").color)
        assertEquals(1, text.getLinkAnnotations(0, text.length).size)
    }

    @Test
    fun boldUsesDesktopEmphasisRatherThanStatusAmberAndItalicsStayItalic() {
        val runs = TranscriptMarkdown.styled("Text **Prüfung** *kursiv* `code`")
        val bold = runs.single { it.text == "Prüfung" }
        assertTrue(TranscriptTypography.strong(bold))
        assertEquals(0xfff5ad46.toInt(), TranscriptTypography.color(bold))
        assertNotEquals(FactoryStyle.AMBER, TranscriptTypography.color(bold))
        val italic = runs.single { it.text == "kursiv" }
        assertEquals(TranscriptDocument.Style.ITALIC, italic.style)
        assertFalse(TranscriptTypography.strong(italic))
        assertEquals(FactoryStyle.TEXT, TranscriptTypography.color(italic))
        assertEquals(TranscriptDocument.Style.CODE, runs.single { it.text == "code" }.style)
        assertEquals(0xff16191f.toInt(), TranscriptTypography.CODE_BACKGROUND)
    }

    @Test
    fun allHeadingLevelsMatchDesktopSizeAndStrongRules() {
        val sizes = listOf(16f, 15.67f, 15.336f, 15.002f, 14.668f, 14.334f)
        for (level in 1..6) {
            val run = TranscriptMarkdown.styled("#".repeat(level) + " Heading").single()
            assertEquals(level, run.headingLevel)
            assertEquals(sizes[level - 1], TranscriptTypography.size(run), .001f)
            assertEquals(level <= 4, TranscriptTypography.strong(run))
        }
    }

    @Test
    fun nestedCodeAndLinksKeepEmphasisAndOriginalTargets() {
        val runs = TranscriptMarkdown.styled("**Text `code` [file](src/main.kt)**")
        assertEquals("Text code file", runs.joinToString("") { it.text })
        assertTrue(runs.all { TranscriptTypography.strong(it) })
        val code = runs.single { it.text == "code" }
        assertEquals(TranscriptDocument.Style.CODE, code.style)
        assertEquals(TranscriptTypography.EMPHASIS, TranscriptTypography.color(code))
        val link = runs.single { it.text == "file" }
        assertEquals("src/main.kt", link.target)
        assertEquals(FactoryStyle.BLUE, TranscriptTypography.color(link))
    }
}
