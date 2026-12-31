package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptPanelComposeTest {
    @get:Rule val compose = createComposeRule()
    private val context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun reviewerDecisionRendersOnceAndUnknownFieldsOrDuplicateKeysRemainLiteral() {
        val known =
            """{"action":"rework","problem":"Original problem","evidence":"Original evidence","followup":"Original followup"}"""
        val extra = """{"action":"approve","extra":"Preserve me"}"""
        val duplicate =
            """{"action":"approve","action":"rework","followup":"Preserve duplicates"}"""
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        OpenCodeTranscript(this, JSONObject().put("role", "reviewer")).apply {
                            for (body in listOf(known, extra, duplicate)) append(
                                JSONObject()
                                    .put("type", "assistant")
                                    .put("finish", "stop")
                                    .put("text", body)
                            )
                        }
                    }
                }
            )
        }
        val rework = context.getString(R.string.open_code_review_rework)
        compose.onAllNodesWithText(rework).assertCountEquals(1)
        compose.onNodeWithText("Original problem").assertIsDisplayed()
        compose
            .onNodeWithText(
                context.getString(R.string.open_code_review_evidence, "Original evidence")
            )
            .assertIsDisplayed()
        compose
            .onNodeWithText(
                context.getString(R.string.open_code_review_followup, "Original followup")
            )
            .assertIsDisplayed()
        compose.onNodeWithText(extra).assertIsDisplayed()
        compose.onNodeWithText(duplicate).assertIsDisplayed()
    }

    @Test
    fun archivedQuestionKeepsBadgeRichBodyAnswerAndOriginalAnchor() {
        lateinit var rows: LinearLayout
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        OpenCodeTranscript(this)
                            .question(
                                "native-question",
                                "**Which option?**",
                                "Original answer",
                                "Beantwortet",
                            )
                    }
                }
            )
        }
        compose.onNodeWithText("Beantwortet").assertIsDisplayed()
        compose.onNodeWithText("Which option?").assertIsDisplayed()
        compose.onNodeWithText("Original answer").assertIsDisplayed()
        compose.runOnIdle {
            val question = rows.getChildAt(0) as TranscriptPanelView
            assertEquals("message/question/native-question/0", question.tag)
            assertEquals(listOf("Beantwortet", "Which option?"), question.textBlocks())
            assertEquals(
                "Which option?",
                TranscriptPreviewCollector.lines(question).last().text.toString(),
            )
        }
    }

    @Test
    fun unsupportedQuestionRendersVerbatimWithoutAnAnswerBadgeOrAction() {
        val question =
            OpenCodeQuestion.forHistory(
                JSONObject(
                    """{"id":"legacy","state":"rejected","external":{"kind":"form","payload":{"questions":[{"question":"**Choose?**","extension":{"custom":true}}]}},"answer":[["<literal>"]]}"""
                )
            )
        val plaintext = requireNotNull(question.plaintext())
        lateinit var rows: LinearLayout
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        OpenCodeTranscript(this).questionPlaintext(question.id(), plaintext)
                    }
                }
            )
        }

        compose.onNodeWithText(plaintext).assertIsDisplayed()
        compose.onAllNodesWithText("Beantwortet").assertCountEquals(0)
        compose.onAllNodesWithText("Antwort senden").assertCountEquals(0)
        compose.runOnIdle {
            val panel = rows.getChildAt(0) as TranscriptPanelView
            assertEquals("message/question/legacy/0", panel.tag)
            assertEquals(listOf(plaintext), panel.textBlocks())
        }
    }

    @Test
    fun followUpLinksCanBeOpenedInAnyOrderUntilConfirmed() {
        val opened = mutableListOf<String>()
        val title = "Folge-Intent erstellen …"
        val source =
            (1..3).joinToString("\n\n") {
                "Brief $it\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"
            }
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        OpenCodeTranscript(this)
                            .append(
                                JSONObject()
                                    .put("type", "assistant")
                                    .put("finish", "stop")
                                    .put("text", source),
                                "native-reply",
                                followUp = { offer ->
                                    TranscriptActionView(
                                        owner,
                                        title,
                                        { opened.add(offer.brief) },
                                        false,
                                    )
                                },
                            )
                    }
                }
            )
        }
        for (index in listOf(1, 0, 2, 1)) compose.onAllNodesWithText(title)[index].performClick()
        compose.runOnIdle {
            assertEquals(listOf("Brief 2", "Brief 1", "Brief 3", "Brief 2"), opened)
        }
    }

    @Test
    fun actionWithoutAvailableCallbackStartsAsAnExecutedNonInteractiveReceipt() {
        val title = "Release anlegen"
        compose.setContent { AndroidView(factory = { TranscriptActionView(it, title, null) }) }
        compose
            .onNodeWithText(context.getString(R.string.direct_action_executed, title))
            .assertIsDisplayed()
            .assert(SemanticsMatcher.keyNotDefined(SemanticsActions.OnClick))
    }
}
