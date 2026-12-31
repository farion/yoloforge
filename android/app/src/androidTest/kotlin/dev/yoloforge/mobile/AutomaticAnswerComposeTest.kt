package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Rule
import org.junit.Test

class AutomaticAnswerComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun nativeQuestionShowsTheRecordedAgentAndReason() {
        val reason = "The intent explicitly selects A."
        val part =
            JSONObject(
                    """
                        {"type":"tool","name":"question","factory_answer_agent":"Orchestrator",
                         "state":{"status":"completed","input":{"questions":[
                             {"question":"Which?","options":[{"label":"A"}]}]},
                             "metadata":{"answers":[["A"]]}}}
                    """
                        .trimIndent()
                )
                .put("factory_answer_reason", reason)
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "question/0", null)
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ToolCardView.create(context, activity, FactoryStyle.CELL, null)
                }
            )
        }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        compose
            .onNodeWithText(context.getString(R.string.question_answer_by_agent, "Orchestrator"))
            .assertIsDisplayed()
        compose
            .onNodeWithText(context.getString(R.string.question_answer_reason, reason))
            .assertIsDisplayed()
    }

    @Test
    fun questionWithoutNativeMessageShowsTheSameAttribution() {
        val reason = "The intent explicitly selects A."
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        OpenCodeTranscript(this)
                            .question(
                                "q",
                                "Which?",
                                "A",
                                "Beantwortet",
                                Pair("Orchestrator", reason),
                            )
                    }
                }
            )
        }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        compose
            .onNodeWithText(
                context.getString(R.string.question_answer_by_agent, "Orchestrator") +
                    "\n" +
                    context.getString(R.string.question_answer_reason, reason)
            )
            .assertIsDisplayed()
    }
}
