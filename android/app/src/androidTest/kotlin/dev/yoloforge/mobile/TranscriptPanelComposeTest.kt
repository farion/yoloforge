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
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptPanelComposeTest {
    @get:Rule val compose = createComposeRule()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun reviewerDecisionRendersOnceAndUnknownFieldsOrDuplicateKeysRemainLiteral() {
        val known = """{"action":"rework","problem":"Original problem","evidence":"Original evidence","followup":"Original followup"}"""
        val extra = """{"action":"approve","extra":"Preserve me"}"""
        val duplicate = """{"action":"approve","action":"rework","followup":"Preserve duplicates"}"""
        compose.setContent {
            AndroidView(factory = { owner ->
                LinearLayout(owner).apply {
                    orientation = LinearLayout.VERTICAL
                    OpenCodeTranscript(this, JSONObject().put("role", "reviewer")).apply {
                        for (body in listOf(known, extra, duplicate)) append(
                            JSONObject().put("type", "assistant").put("finish", "stop").put("text", body))
                    }
                }
            })
        }
        val rework = context.getString(R.string.open_code_review_rework)
        compose.onAllNodesWithText(rework).assertCountEquals(1)
        compose.onNodeWithText("Original problem").assertIsDisplayed()
        compose.onNodeWithText(context.getString(R.string.open_code_review_evidence, "Original evidence")).assertIsDisplayed()
        compose.onNodeWithText(context.getString(R.string.open_code_review_followup, "Original followup")).assertIsDisplayed()
        compose.onNodeWithText(extra).assertIsDisplayed()
        compose.onNodeWithText(duplicate).assertIsDisplayed()
    }

    @Test
    fun archivedQuestionKeepsBadgeRichBodyAnswerAndOriginalAnchor() {
        lateinit var rows: LinearLayout
        compose.setContent {
            AndroidView(factory = { owner ->
                LinearLayout(owner).apply {
                    orientation = LinearLayout.VERTICAL
                    rows = this
                    OpenCodeTranscript(this).question("native-question", "**Which option?**", "Original answer", "Beantwortet")
                }
            })
        }
        compose.onNodeWithText("Beantwortet").assertIsDisplayed()
        compose.onNodeWithText("Which option?").assertIsDisplayed()
        compose.onNodeWithText("\nOriginal answer\n").assertIsDisplayed()
        compose.runOnIdle {
            val question = rows.getChildAt(0) as TranscriptPanelView
            assertEquals("message/question/native-question/0", question.tag)
            assertEquals(listOf("Beantwortet", "Which option?"), question.textBlocks())
            assertEquals("Which option?", OpenCodeTranscript.previewLines(question).last().text().toString())
        }
    }

    @Test
    fun directActionIsClaimedBeforeItsCallbackAndQueuedClicksCannotStartItTwice() {
        var calls = 0
        lateinit var rows: LinearLayout
        val title = "Folge-Intent erstellen …"
        val source = "Original brief\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"
        val action = requireNotNull(DirectAction.parse(source))
        val executed = context.getString(R.string.direct_action_executed, title)
        compose.setContent {
            AndroidView(factory = { owner ->
                LinearLayout(owner).apply {
                    orientation = LinearLayout.VERTICAL
                    rows = this
                    OpenCodeTranscript(this).append(
                        JSONObject().put("type", "assistant").put("finish", "stop").put("text", source),
                        "native-reply", emptyList(), null, action, Runnable {
                            assertEquals(executed, (rows.getChildAt(rows.childCount - 1) as TranscriptActionView).text())
                            calls++
                        },
                    )
                }
            })
        }
        compose.onNodeWithText("Original brief").assertIsDisplayed()
        val click = requireNotNull(compose.onNodeWithText(title).fetchSemanticsNode().config[SemanticsActions.OnClick].action)
        compose.runOnIdle {
            assertEquals(0, calls)
            click()
            click()
            assertEquals(1, calls)
        }
        compose.onNodeWithText(executed).assertIsDisplayed()
            .assert(SemanticsMatcher.keyNotDefined(SemanticsActions.OnClick))
    }

    @Test
    fun actionWithoutAvailableCallbackStartsAsAnExecutedNonInteractiveReceipt() {
        val title = "Release anlegen"
        compose.setContent { AndroidView(factory = { TranscriptActionView(it, title, null) }) }
        compose.onNodeWithText(context.getString(R.string.direct_action_executed, title)).assertIsDisplayed()
            .assert(SemanticsMatcher.keyNotDefined(SemanticsActions.OnClick))
    }
}
