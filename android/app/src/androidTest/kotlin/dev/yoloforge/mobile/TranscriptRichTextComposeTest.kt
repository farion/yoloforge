package dev.yoloforge.mobile

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.UriHandler
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptRichTextComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun localAndWebLinksRequireExplicitClickAndKeepOriginalTargetsAcrossRecomposition() {
        val calls = mutableListOf<String>()
        val state = mutableStateOf(0)
        val runs =
            TranscriptMarkdown.styled(
                "Die Datei [`Bericht`](docs/new%20report.md#L4) [Website](https://example.com)"
            )
        compose.setContent {
            state.value
            CompositionLocalProvider(
                LocalUriHandler provides
                    object : UriHandler {
                        override fun openUri(uri: String) {
                            calls.add("web:$uri")
                        }
                    }
            ) {
                YoloTheme {
                    TranscriptRichText(listOf(RichTranscriptBlock.Prose(runs))) {
                        calls.add("file:$it")
                    }
                }
            }
        }
        compose.runOnIdle { state.value++ }
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        clickText("Bericht")
        compose.runOnIdle { assertEquals(listOf("file:docs/new%20report.md#L4"), calls) }
        clickText("Website")
        compose.runOnIdle { assertEquals("web:https://example.com", calls.last()) }
    }

    @Test
    fun tableValuesAndNumberedDiffAreAvailableInComposeSemantics() {
        val row =
            TranscriptDocument.TableRow(
                listOf(
                    TranscriptMarkdown.styled("Datei") to TranscriptMarkdown.styled("src/main.kt"),
                    TranscriptMarkdown.styled("Status") to TranscriptMarkdown.styled("unverändert"),
                )
            )
        compose.setContent {
            YoloTheme {
                TranscriptRichText(
                    listOf(
                        RichTranscriptBlock.TableRow(row.cells),
                        RichTranscriptBlock.Code(
                            TranscriptCode.project("@@ -8 +9 @@\n-before\n+after", "diff", true),
                            FactoryStyle.TEXT,
                            true,
                        ),
                    )
                )
            }
        }
        compose.onNodeWithText("Datei: src/main.kt").assertExists()
        compose.onNodeWithText("Status: unverändert").assertExists()
        compose.onNodeWithText("  8  -before").assertExists()
        compose.onNodeWithText("  9  +after").assertExists()
    }

    private fun clickText(label: String) {
        val node = compose.onNodeWithText("Die Datei Bericht Website")
        val layouts = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val layout = layouts.single()
        val box = layout.getBoundingBox(layout.layoutInput.text.text.indexOf(label))
        node.performTouchInput { click(Offset(box.center.x, box.center.y)) }
    }
}
