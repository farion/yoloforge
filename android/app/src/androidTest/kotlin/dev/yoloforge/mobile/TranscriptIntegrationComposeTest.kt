package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Real renderer integration: nested compositions are attached to a lifecycle-owning test host. */
class TranscriptIntegrationComposeTest {
    @get:Rule val compose = createComposeRule()
    private lateinit var rows: LinearLayout

    private fun host(width: Int = 320, render: (OpenCodeTranscript) -> Unit) {
        compose.setContent {
            Box(Modifier.width(width.dp)) {
                AndroidView(
                    factory = { context ->
                        LinearLayout(context).apply {
                            orientation = LinearLayout.VERTICAL
                            rows = this
                            render(OpenCodeTranscript(this))
                        }
                    }
                )
            }
        }
    }

    @Test
    fun assistantLongLinksRetainStylesAndNeverExposeTheirDestinationAsVisibleText() {
        val url =
            "https://github.com/example/project/blob/main/" +
                "long-path".repeat(35) +
                "/shell.rs?a=1&b=2#L317-L334"
        val source =
            "### Tool-Aufrufe eindeutig anzeigen\n\nDie [native OpenCode-TUI]($url) zeigt `Writing command…`.\n\n**Ziel:**\n- [Text](file:///tmp/test)"
        host {
            it.append(
                JSONObject()
                    .put("type", "assistant")
                    .put(
                        "content",
                        JSONArray().put(JSONObject().put("type", "text").put("text", source)),
                    )
            )
            it.finish()
        }
        val visible =
            "Tool-Aufrufe eindeutig anzeigen\n\nDie native OpenCode-TUI zeigt Writing command….\n\nZiel:\n• Text"
        val text = layout(visible).layoutInput.text
        assertEquals(visible, text.text)
        assertEquals(1, text.getLinkAnnotations(0, text.length).size)
        assertEquals(
            url,
            (text.getLinkAnnotations(0, text.length).single().item
                    as androidx.compose.ui.text.LinkAnnotation.Clickable)
                .tag,
        )
        assertTrue(
            text.spanStyles.any {
                it.item.fontWeight == androidx.compose.ui.text.font.FontWeight.Bold
            }
        )
        assertTrue(TranscriptMarkdown.isPromptMarkdown("[Dokumentation]($url)"))
        assertFalse(
            TranscriptMarkdown.html("![Bild]($url) [Script](javascript:alert)").contains("<a ")
        )
    }

    @Test
    fun archivedAndSubmittedMarkdownPromptsShareTheSameRichRendering() {
        val source = "Projektauftrag\n\n## Ziel\n\n- **Prüfen** mit `cargo test`"
        host {
            it.append(
                JSONObject()
                    .put("type", "user")
                    .put(
                        "parts",
                        JSONArray().put(JSONObject().put("type", "text").put("text", source)),
                    )
            )
            it.submittedPrompt(source, FactoryStyle.BLUE)
            it.finish()
        }
        compose
            .onAllNodesWithText("Projektauftrag\n\nZiel\n\n• Prüfen mit cargo test")
            .assertCountEquals(2)
    }

    @Test
    fun compactionRetainsStatusRichSummaryFailuresAndUnknownPayloadFallback() {
        host { renderer ->
            listOf(
                    """{"type":"compaction","status":"completed","reason":"auto","metadata":{"keepID":"msg_keep"},"summary":"## Objective\n\n- Fix the **sync indicator**.\n\n## Next Move\n\nCheck the green mark."}""",
                    """{"type":"compaction","status":"running","reason":"manual","summary":"Partial summary"}""",
                    """{"type":"compaction","status":"failed","reason":"manual","error":{"message":"Model timed out"}}""",
                    """{"type":"compaction","status":"new-status","reason":"auto","summary":{"body":"Future payload"}}""",
                    """{"kind":"compaction","text":"**Excerpt summary**"}""",
                )
                .forEach { renderer.append(JSONObject(it)) }
            renderer.finish()
        }
        compose
            .onNodeWithText(
                "Objective\n\n• Fix the sync indicator.\n\nNext Move\n\nCheck the green mark."
            )
            .assertExists()
        compose.onNodeWithText("Partial summary").assertExists()
        compose.onNodeWithText("Excerpt summary").assertExists()
        compose.runOnIdle {
            val native = nativeTexts(rows)
            val context = rows.context
            assertTrue(
                native.any {
                    it ==
                        context.getString(R.string.open_code_compacted) +
                            " · " +
                            context.getString(R.string.open_code_compaction_auto)
                }
            )
            assertTrue(native.any { it.contains(context.getString(R.string.open_code_compacting)) })
            assertTrue(
                native.any { it.contains(context.getString(R.string.open_code_compaction_failed)) }
            )
            assertTrue(native.any { it == "Model timed out" })
            assertTrue(native.any { it.contains("new-status") && it.contains("Future payload") })
        }
        compose.onNodeWithText("keepID", substring = true).assertDoesNotExist()
    }

    @Test
    fun tableWrapsAndPatchKeepsSourceNumbersSyntaxAndPlainTextFences() {
        host(220) {
            it.append(
                JSONObject()
                    .put("type", "assistant")
                    .put(
                        "text",
                        """
                            | Feld | Wert |
                            | --- | --- |
                            | Pfad | `a|b` mit einem längeren Text für den Umbruch |

                            ~~~diff
                            --- a/demo.py
                            +++ b/demo.py
                            @@ -20 +30 @@
                            -old = True
                            +new = False
                            ~~~

                            ```text
                            return 123
                            ```
                        """
                            .trimIndent(),
                    )
                    .put("time", JSONObject().put("created", 0).put("completed", 1000))
            )
            it.append(
                JSONObject()
                    .put("type", "factory_publication")
                    .put("publication", JSONObject().put("outcome", "managed"))
            )
            it.finish()
        }
        assertTrue(layout("Wert: a|b mit einem längeren Text für den Umbruch").lineCount > 1)
        compose.onNodeWithText(" 20  -old = True").assertExists()
        val added = layout(" 30  +new = False").layoutInput.text
        assertEquals(1, added.spanStyles.size)
        assertTrue(layout("return 123").layoutInput.text.spanStyles.isEmpty())
        compose.onNodeWithText("1.0 s · Änderungen übernommen").assertExists()
    }

    @Test
    fun factoryDisclosureKeepsUserAndAttachmentVisibleAndDoesNotLoseContentAcrossResize() {
        val width = mutableStateOf(220)
        val instructions = "\n\nInterne Vorgabe\n\nFactory workflow handoff:\nRunner-Zusatz"
        compose.setContent {
            Box(Modifier.width(width.value.dp)) {
                AndroidView(
                    factory = { context ->
                        LinearLayout(context).apply {
                            orientation = LinearLayout.VERTICAL
                            rows = this
                            val spec =
                                JSONObject()
                                    .put("prompt", "Original\n\nInterne Vorgabe")
                                    .put("user_prompt", "Original")
                            val prompt =
                                JSONObject()
                                    .put("type", "user")
                                    .put("id", "msg_factory_run")
                                    .put(
                                        "parts",
                                        JSONArray()
                                            .put(
                                                JSONObject()
                                                    .put("type", "text")
                                                    .put("text", "Original$instructions")
                                            )
                                            .put(
                                                JSONObject()
                                                    .put("type", "file")
                                                    .put("name", "Sichtbarer Anhang")
                                            ),
                                    )
                            OpenCodeTranscript(this).apply {
                                append(
                                    prompt,
                                    "msg_factory_run",
                                    emptyList(),
                                    TranscriptPrompt.Metadata.from(spec),
                                )
                                finish()
                            }
                        }
                    }
                )
            }
        }
        lateinit var factory: TranscriptPromptView
        var collapsedHeight = 0
        compose.runOnIdle {
            factory = rows.getChildAt(0) as TranscriptPromptView
            assertFalse(factory.factoryOpen())
            collapsedHeight = rows.getChildAt(0).height
        }
        compose.onNodeWithText("Original", substring = true).assertExists()
        compose.onNodeWithText("Sichtbarer Anhang", substring = true).assertExists()
        compose
            .onNodeWithContentDescription(
                "${rows.context.getString(R.string.prompt_additional_instructions)} · ausklappen"
            )
            .performClick()
        compose.onNodeWithText(instructions).assertExists()
        compose.runOnIdle {
            assertTrue(factory.factoryOpen())
            assertTrue(rows.getChildAt(0).height > collapsedHeight)
        }
        compose
            .onNodeWithContentDescription(
                "${rows.context.getString(R.string.prompt_additional_instructions)} · einklappen"
            )
            .performClick()
        compose.onNodeWithText(instructions).assertIsNotDisplayed()
        compose.runOnIdle {
            assertEquals(collapsedHeight, rows.getChildAt(0).height)
            width.value = 600
        }
        compose.runOnIdle { assertFalse(factory.factoryOpen()) }
        compose.onNodeWithText("Original", substring = true).assertExists()
        compose.onNodeWithText("Sichtbarer Anhang", substring = true).assertExists()
    }

    @Test
    fun orchestratorJsonRemainsLiteralWithMultipleSyntaxColorsWhileProseStillUsesMarkdown() {
        val json = """{"intent_title":"A **literal** title","extra":[true,-2,null]}"""
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        OpenCodeTranscript(this, JSONObject().put("role", "orchestrator")).apply {
                            append(
                                JSONObject()
                                    .put("type", "assistant")
                                    .put("finish", "stop")
                                    .put(
                                        "content",
                                        JSONArray()
                                            .put(JSONObject().put("type", "text").put("text", json)),
                                    )
                            )
                            append(
                                JSONObject()
                                    .put("type", "assistant")
                                    .put("text", "{} **Weitere Details**")
                            )
                            finish()
                        }
                    }
                }
            )
        }
        val code = layout(json).layoutInput.text
        assertTrue(code.spanStyles.map { it.item.color }.distinct().size > 1)
        compose.onNodeWithText("{} Weitere Details").assertExists()
    }

    private fun layout(text: String): TextLayoutResult {
        val layouts = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(text).performSemanticsAction(SemanticsActions.GetTextLayoutResult) {
            it(layouts)
        }
        return layouts.single()
    }

    private fun nativeTexts(view: View): List<String> =
        when (view) {
            is TranscriptPanelView -> view.textBlocks()
            is TextView -> listOf(view.text.toString())
            is ViewGroup -> (0 until view.childCount).flatMap { nativeTexts(view.getChildAt(it)) }
            else -> emptyList()
        }
}
