package dev.yoloforge.mobile

import kotlin.test.*

class TranscriptDocumentTest {
    private fun plain(runs: List<TranscriptDocument.Inline>): String =
        runs.joinToString("") { it.text }

    @Test
    fun nativeMarkupUnknownHtmlAndImagesRemainLiteralAndNeverBecomeRequests() {
        val source =
            "<script>alert(1)</script> ![remote](https://example.com/image.png) [unsafe](javascript:alert)"
        val document = TranscriptMarkdown.parse(source)
        val runs = document.blocks.flatMap { (it as TranscriptDocument.Prose).lines }
        assertEquals(source, plain(runs))
        assertTrue(runs.all { it.target == null })
        assertTrue(runs.all { it.style == TranscriptDocument.Style.PLAIN })
    }

    @Test
    fun localAndWebLinksRetainOriginalTargetAndNestedCodeStyle() {
        val runs =
            TranscriptMarkdown.styled(
                "[`Bericht`](docs/new%20report.md#L4) [Website](https://example.com)"
            )
        val file = runs.single { it.text == "Bericht" }
        assertEquals("docs/new%20report.md#L4", file.target)
        assertEquals(TranscriptDocument.Style.CODE, file.style)
        assertEquals("https://example.com", runs.single { it.text == "Website" }.target)
    }

    @Test
    fun headingsRetainInlineStylesWithoutLosingTheirEmphasis() {
        val runs = TranscriptMarkdown.styled("# **Bold** `code` [file](src/main.kt)")
        assertEquals("Bold code file", plain(runs))
        assertTrue(runs.all { it.strong })
        assertEquals(TranscriptDocument.Style.CODE, runs.single { it.text == "code" }.style)
    }

    @Test
    fun headingLevelsRetainDesktopStrongRulesAndExplicitBoldInSmallHeadings() {
        for (level in 1..6) {
            val runs = TranscriptMarkdown.styled("#".repeat(level) + " Heading `code` **bold**")
            assertTrue(runs.all { it.headingLevel == level })
            assertEquals(level <= 4, runs.single { it.text == "Heading " }.strong)
            assertEquals(level <= 4, runs.single { it.text == "code" }.strong)
            assertEquals(TranscriptDocument.Style.BOLD, runs.single { it.text == "bold" }.style)
        }
    }

    @Test
    fun boldKeepsNestedCodeLinksAndCompatibilityHtml() {
        val source = "**Text `code` [file](src/main.kt)**"
        val runs = TranscriptMarkdown.styled(source)
        assertEquals("Text code file", plain(runs))
        val code = runs.single { it.text == "code" }
        assertEquals(TranscriptDocument.Style.CODE, code.style)
        assertTrue(code.strong)
        val link = runs.single { it.text == "file" }
        assertEquals("src/main.kt", link.target)
        assertEquals(TranscriptDocument.Style.BOLD, link.style)
        assertTrue(TranscriptMarkdown.html(source).contains("<b><tt>code</tt></b>"))
    }

    @Test
    fun unclosedStreamingFenceAndMixedNewlinesPreserveEveryCodeLine() {
        val document =
            TranscriptMarkdown.parse(
                "Antwort\r\n~~~kotlin\rval x = 1\r\n\n~~~\n```json\n{\"partial\":"
            )
        val code = document.blocks.filterIsInstance<TranscriptDocument.Code>()
        assertEquals(listOf("kotlin", "json"), code.map { it.language })
        assertEquals("val x = 1\n", code[0].text)
        assertEquals("{\"partial\":", code[1].text)
    }

    @Test
    fun shorterOrWrongFenceDoesNotConsumeStreamingContent() {
        val source = "````text\n```\n~~~\n````"
        val code = TranscriptMarkdown.parse(source).blocks.single() as TranscriptDocument.Code
        assertEquals("```\n~~~", code.text)
    }

    @Test
    fun tableProjectionRetainsEscapedPipesCodePipesExtraCellsAndSurroundingText() {
        val document =
            TranscriptMarkdown.parse(
                "Before\n| Name | Value |\n| --- | :---: |\n| a\\|b | `x|y` | extra |\nAfter"
            )
        val row = document.blocks.filterIsInstance<TranscriptDocument.TableRow>().single()
        assertEquals(listOf("Name", "Value", ""), row.cells.map { plain(it.first) })
        assertEquals(listOf("a|b", "x|y", "extra"), row.cells.map { plain(it.second) })
        assertEquals(
            listOf("Before", "After"),
            document.blocks.filterIsInstance<TranscriptDocument.Prose>().map { plain(it.lines) },
        )
    }

    @Test
    fun emptyTableDoesNotHideHeadingsAndProsePipeIsNotATable() {
        val document = TranscriptMarkdown.parse("| Name | Value |\n| --- | --- |")
        assertEquals(
            "Name | Value",
            plain((document.blocks.single() as TranscriptDocument.Prose).lines),
        )
        assertEquals(
            "a | b",
            plain(
                (TranscriptMarkdown.parse("a | b").blocks.single() as TranscriptDocument.Prose)
                    .lines
            ),
        )
    }

    @Test
    fun largePromptHeuristicDoesNotTruncateActualDocument() {
        val text = "😀".repeat(40_000) + "\n# Last line"
        assertFalse(TranscriptMarkdown.isPromptMarkdown(text))
        val lines =
            (TranscriptMarkdown.parse(text).blocks.single() as TranscriptDocument.Prose).lines
        assertEquals("😀".repeat(40_000) + "\nLast line", plain(lines))
    }

    @Test
    fun promptBudgetCountsUtf8BytesIncludingSupplementaryCharacters() {
        val exact = "# ab" + "😀".repeat(16383)
        assertTrue(TranscriptMarkdown.isPromptMarkdown(exact))
        assertFalse(TranscriptMarkdown.isPromptMarkdown(exact + "x"))
    }

    @Test
    fun locationTargetsDoNotAdmitNetworkPathsControlCharactersOrActiveSchemes() {
        for (target in
            listOf(
                "https://example.com/report.md",
                "//example.com/share",
                "#overview",
                "javascript:alert(1)",
                "",
                "//server/file",
                "\\\\server\\file",
                "javascript:x",
                "data:text/plain,x",
                "a\nb",
                "a\u009fb",
                "#L4",
                "?query",
            )) assertFalse(TranscriptMarkdown.localFileTarget(target), target)
        for (target in
            listOf(
                "docs/report.md#L1",
                "README.md",
                "file:///work/docs/report.md",
                "C:\\work\\README.md",
                "file:///work/a.kt",
                "C:\\work\\a.kt",
                "../src/a.kt#L3",
                "docs/new%20file.md",
            )) assertTrue(TranscriptMarkdown.localFileTarget(target), target)
    }
}
