package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class TranscriptCardTest {
    @Test
    fun panelKeepsRawFallbackAndRichTextInOrder() {
        val raw = "  {\"future\": true}\n\n  details  "
        val parts =
            listOf(
                TranscriptPanelPart.Text(raw, FactoryColors.MUTED),
                TranscriptPanelPart.Rich(
                    TranscriptRichTextProjection.markdown("**Answer** [file](src/main.kt)")
                ),
            )
        assertEquals(listOf(raw, "Answer file"), parts.panelTextBlocks())
    }

    @Test
    fun toolTextUsesRenderedCodeLinesWithoutActivityOrFormattingPrefixes() {
        val state =
            ToolCardState(
                listOf(
                    ToolCardLine("read", active = true),
                    ToolCardLine(
                        "source",
                        code = listOf(TranscriptCodeLine("  first"), TranscriptCodeLine("")),
                        fileRead = true,
                    ),
                ),
                cut = false,
            )
        assertEquals(listOf("read", "  first", ""), state.textBlocks())
        assertEquals("read", CompactToolCall("read", "", "running").text)
    }
}
