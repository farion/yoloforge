package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class TranscriptCodeTest {
    @Test
    fun diffUsesOriginalSourceNumbersAndKeepsHeadersContextAndTrailingLines() {
        val lines =
            TranscriptCode.project(
                "--- a/a.kt\n+++ b/a.kt\n@@ -8,2 +12,2 @@\n-old\n+new\n context\n",
                "diff",
                true,
            )
        assertEquals(
            listOf(
                "  1  --- a/a.kt",
                "  2  +++ b/a.kt",
                "  3  @@ -8,2 +12,2 @@",
                "  8  -old",
                " 12  +new",
                " 13   context",
                "  7  ",
            ),
            lines.map { it.text },
        )
        assertEquals(TranscriptCodeLine.Tone.BASE, lines[0].tone)
        assertEquals(TranscriptCodeLine.Tone.REMOVED, lines[3].tone)
        assertEquals(TranscriptCodeLine.Tone.ADDED, lines[4].tone)
    }

    @Test
    fun jsonKeysStringsNumbersAndBooleansUseDistinctSyntaxRoles() {
        val text = "{\"key\": \"escaped\\\"value\", \"count\": -12, \"flag\": true}"
        val line = TranscriptCode.project(text, "json", true).single()
        val roles = line.tokens.associate { text.substring(it.start, it.end) to it.tone }
        assertEquals(TranscriptCodeLine.Tone.KEYWORD, roles["\"key\""])
        assertEquals(TranscriptCodeLine.Tone.STRING, roles["\"escaped\\\"value\""])
        assertEquals(TranscriptCodeLine.Tone.NUMBER, roles["-12"])
        assertEquals(TranscriptCodeLine.Tone.KEYWORD, roles["true"])
        assertEquals(text, line.text)
    }

    @Test
    fun plainAndUnhighlightedOutputRemainExactIncludingWhitespace() {
        val text = "  fn example() {\n\treturn \"😀\";\n}\n"
        for ((language, highlight) in listOf("plaintext" to true, "kotlin" to false)) {
            val line = TranscriptCode.project(text, language, highlight).single()
            assertEquals(text, line.text)
            assertTrue(line.tokens.isEmpty())
        }
    }

    @Test
    fun patchSyntaxNeverHighlightsTheAddedLineNumberAsSource() {
        val line = TranscriptCode.project("+val x = 42", "patch", true).single()
        assertEquals("  1  +val x = 42", line.text)
        assertTrue(line.tokens.all { it.start >= 5 })
        assertEquals("42", line.tokens.single().let { line.text.substring(it.start, it.end) })
    }

    @Test
    fun invalidLargeSourceNumbersUseSequentialNumbersInsteadOfFailingRendering() {
        val lines =
            TranscriptCode.project("@@ -999999999999999999999 +1 @@\n-old\n+new", "patch", true)
        assertEquals("  2  -old", lines[1].text)
        assertEquals("  1  +new", lines[2].text)
    }
}
