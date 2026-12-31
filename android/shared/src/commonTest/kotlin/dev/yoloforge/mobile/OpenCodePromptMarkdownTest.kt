package dev.yoloforge.mobile

import kotlin.test.*

class OpenCodePromptMarkdownTest {
    @Test
    fun detectsMarkdownWithoutTreatingPlainTextAsMarkup() {
        for (text in
            arrayOf<String>(
                "Bitte prüfen.\n\n  Pfad: src/a_b.rs",
                "#42 und 2 * 3",
                "\\*wörtlich\\*",
                "    eingerückter Klartext",
                "<details>Originalinhalt</details>",
            )) assertFalse(TranscriptMarkdown.isPromptMarkdown(text), text)
        for (text in
            arrayOf<String>(
                "## Ziel",
                "- Eintrag",
                "1. Eintrag",
                "**Fett**",
                "`src/a_b.rs`",
                "```rust\nlet a = 1;\n```",
                "| A | B |\n| --- | --- |\n| 1 | 2 |",
            )) assertTrue(TranscriptMarkdown.isPromptMarkdown(text), text)
    }
}
