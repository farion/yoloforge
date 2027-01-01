package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import androidx.compose.foundation.layout.height
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ReviewReworkRenderTest {
    @get:Rule val compose = createComposeRule()
    private val context
        get() = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun clickingEitherReceiptJumpsToTheExactLoadedAnswerRatherThanTheLatestRun() {
        fun message(owner: String, id: String, text: String, n: Long, finish: String = "stop") =
            ConversationHistory.Message(
                owner,
                JSONObject()
                    .put("id", id)
                    .put("type", "assistant")
                    .put("finish", finish)
                    .put("text", text),
                n,
                n,
            )
        val firstReview =
            """{"action":"rework","problem":"First finding","evidence":"First evidence","followup":"First change"}"""
        val secondReview =
            """{"action":"rework","problem":"Second finding","evidence":"Second evidence","followup":"Second change"}"""
        val rows =
            listOf(
                message("review-1", "first-interim", secondReview, 1, "tool-calls"),
                message("review-1", "first-answer", firstReview, 2),
                message("impl-1", "impl-first", "Implementation output\n\n".repeat(34), 3),
                message("review-2", "second-answer", secondReview, 4),
                message("impl-2", "impl-second", "Implementation output\n\n".repeat(34), 5),
            )
        val events =
            listOf(
                JSONObject(
                    """{"review_rework":true,"command_id":"review-1","message":"First receipt"}"""
                ),
                JSONObject(
                    """{"review_rework":true,"command_id":"review-2","message":"Second receipt"}"""
                ),
                JSONObject("""{"command_id":"review-2","message":"Ordinary event"}"""),
            )
        val targets = TranscriptReviewNavigation.targets(events, rows)
        assertEquals(
            mapOf(
                "review-1" to "message/first-answer/review-answer",
                "review-2" to "message/second-answer/review-answer",
            ),
            targets,
        )
        lateinit var list: TranscriptList
        var anchorRestored: Boolean? = null
        compose.setContent {
            AndroidView(
                modifier = Modifier.height(360.dp),
                factory = { host ->
                    TranscriptList(host).also { scroller ->
                        list = scroller
                        scroller.install(LinearLayout(host), LinearLayout(host))
                        val document = TranscriptRows(host).apply { begin() }
                        for (row in rows) {
                            val role =
                                if (row.source.startsWith("review-")) "reviewer" else "implementer"
                            OpenCodeTranscript(document, JSONObject().put("role", role)).apply {
                                append(row.value)
                                finish()
                            }
                        }
                        for (event in events) {
                            val text = event.getString("message")
                            val target =
                                TranscriptReviewNavigation.command(event)?.let(targets::get)
                            document.defer(text, event) {
                                IntentHistoryActivityView(
                                    host,
                                    text,
                                    open =
                                        target?.let { key ->
                                            {
                                                scroller.restore(
                                                    TranscriptAnchors.Anchor(key, 0),
                                                    { true },
                                                ) {
                                                    anchorRestored = it
                                                }
                                            }
                                        },
                                )
                            }
                        }
                        scroller.publish(document)
                    }
                },
            )
        }
        for ((ordinal, other, original) in
            listOf(
                Triple("First", "Second", firstReview),
                Triple("Second", "First", secondReview),
            )) {
            compose.onNodeWithText("$ordinal receipt").performClick()
            compose.onNodeWithText("$ordinal finding").assertIsDisplayed()
            compose.onNodeWithText("$other finding").assertDoesNotExist()
            assertEquals(true, anchorRestored)
            val disclosure = context.getString(R.string.review_original_answer)
            compose.onNodeWithText(original).assertDoesNotExist()
            compose.onNodeWithText(disclosure).performClick()
            compose.onNodeWithText(original).assertIsDisplayed()
            compose.runOnIdle { list.jumpToEnd() }
        }
    }

    @Test
    fun concreteReworkAndStructuredContextPrecedeTheUnchangedFactoryInstructions() {
        val opening =
            "Continue the latest goal agreed in this OpenCode conversation, even if it differs from the original intent."
        val contextJson =
            """[{"user":"Retain current behavior","followup_prompts":["Use the shared control"],"answered_questions":[{"question":{"questions":[{"question":"Which control?"}]},"answer":[["The existing one"]]}],"extra":{"future":"Custom data"}}]"""
        val profile = "\n\nProject execution profile:\nTest command: run project checks"
        val original =
            "$opening\nChronologische Nutzervorgaben (spätere Korrekturen haben Vorrang):\n" +
                "$contextJson Address only the remaining work identified by the text review; do not repeat completed work or external side effects.\n\n" +
                "Bind the action to the exact run." +
                profile +
                BuildConfig.REWORK_WORKTREE +
                "\n" +
                BuildConfig.REWORK_HANDOFF
        val spec =
            JSONObject(
                """{"role":"implementer","user_prompt":"","profile":{"test_command":"run project checks"}}"""
            )
        val message = JSONObject().put("id", "followup").put("type", "user").put("text", original)
        compose.setContent {
            AndroidView(
                factory = { host ->
                    LinearLayout(host).apply {
                        orientation = LinearLayout.VERTICAL
                        OpenCodeTranscript(this, spec)
                            .append(message, prompt = TranscriptPrompt.Metadata.from(spec))
                    }
                }
            )
        }
        for (text in
            listOf(
                "Bind the action to the exact run.",
                "Retain current behavior",
                "Use the shared control",
                "Which control?",
                "The existing one",
                "Custom data",
            )) {
            compose.onAllNodesWithText(text).assertCountEquals(1)
        }
        val change =
            compose
                .onNodeWithText("Bind the action to the exact run.")
                .fetchSemanticsNode()
                .boundsInRoot
        val context =
            compose.onNodeWithText("Retain current behavior").fetchSemanticsNode().boundsInRoot
        assertTrue(change.top < context.top)
        compose.onNodeWithText(opening, substring = true).assertDoesNotExist()
        compose.onNodeWithText(contextJson, substring = true).assertDoesNotExist()
        compose.onNodeWithText("run project checks", substring = true).assertDoesNotExist()
        compose.onNodeWithText(this.context.getString(R.string.rework_full_order)).performClick()
        compose.onNodeWithText(original).assertExists()

        val unknown =
            TranscriptReworkPrompt.parse(original.replace(contextJson, "Opaque context"), profile)
        assertEquals("Opaque context", unknown?.context?.single()?.text)
        assertEquals("Bind the action to the exact run.", unknown?.followup)
    }
}
