package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptNoticeComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun retryAndFailureDisappearOnRecoveryButOtherSessionsAndArchivesRemain() {
        lateinit var rows: LinearLayout
        lateinit var transcript: OpenCodeTranscript
        val error = JSONObject("""{"message":"WebSocket closed with code 1000"}""")
        val retry =
            JSONObject()
                .put("type", "assistant")
                .put("retry", JSONObject().put("attempt", 2).put("at", 1).put("error", error))
        val failure = JSONObject().put("type", "assistant").put("error", error)
        val original = retry.toString()
        compose.setContent {
            AndroidView(
                factory = { host ->
                    LinearLayout(host).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        OpenCodeTranscript(this).append(failure)
                        transcript = OpenCodeTranscript(this)
                        transcript.append(retry)
                        transcript.append(failure)
                    }
                }
            )
        }
        compose.runOnIdle {
            assertEquals(3, rows.childCount)
            transcript.append(JSONObject("""{"type":"assistant","content":[]}"""))
            assertEquals(
                3,
                (0 until rows.childCount).count { rows.getChildAt(it) is TranscriptNoticeView },
            )
            transcript.append(JSONObject("""{"type":"assistant","text":"Working again"}"""))
            assertEquals(
                1,
                (0 until rows.childCount).count { rows.getChildAt(it) is TranscriptNoticeView },
            )
            assertEquals(original, retry.toString())
        }
    }

    @Test
    fun retryDetailsAndTechnicalDialogExposeAllCapturedFieldsOnlyAfterExplicitActions() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val detail = "Connection lost while reading the response: ECONNRESET"
        val error =
            JSONObject()
                .put("type", "provider.transport")
                .put("message", detail)
                .put("status", 200)
                .put(
                    "response",
                    JSONObject().put("body", """{"error":{"code":"server_error","param":null}}"""),
                )
        val message =
            JSONObject()
                .put("type", "assistant")
                .put("id", "msg_retry")
                .put("agent", "build")
                .put(
                    "retry",
                    JSONObject().put("attempt", 2).put("at", 1796677127832L).put("error", error),
                )
        compose.setContent {
            AndroidView(
                factory = { hostContext ->
                    TranscriptNoticeView.create(
                        hostContext,
                        requireNotNull(TranscriptNoticeProjection.retry(message)),
                    )
                }
            )
        }
        val heading = context.getString(R.string.open_code_retry_scheduled, 2L)
        val line = noticeLine(heading, detail)
        assertEquals(Color(FactoryStyle.AMBER), layout(line).layoutInput.style.color)
        assertEquals(1, layout(line).lineCount)
        compose.onNodeWithText("provider.transport", substring = true).assertDoesNotExist()
        for (obsoleteLabel in listOf("OpenCode-Details", "OpenCode details")) {
            compose.onNodeWithText(obsoleteLabel).assertDoesNotExist()
        }
        compose.onNodeWithText("server_error", substring = true).assertDoesNotExist()
        compose.onNodeWithText(line).performClick()
        compose.onNodeWithText("id: msg_retry", substring = true).assertExists()
        compose.onNodeWithText("at: 1796677127832", substring = true).assertExists()
        compose.onNodeWithText("code: server_error", substring = true).assertExists()
        compose.onNodeWithText("param: null", substring = true).assertExists()
        compose
            .onNodeWithText(context.getString(R.string.open_code_close_technical_details))
            .performClick()
        compose.onNodeWithText("code: server_error", substring = true).assertDoesNotExist()
    }

    @Test
    fun modelTurnAndMarkerFailuresKeepTheExactIntentionalInterruptionContract() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val current = mutableStateOf(JSONObject())
        var mountedMessages = 0
        var expectedMounts = 1 // Initial empty message.
        compose.setContent {
            val message = current.value
            // The renderer owns Compose state (e.g. TranscriptFooterView.markOutcome).
            // Do not observe its reads/writes from AndroidView.update: that would
            // invalidate the update and reconstruct the transcript indefinitely.
            key(message) {
                AndroidView(
                    factory = { host ->
                        mountedMessages++
                        LinearLayout(host).apply {
                            orientation = LinearLayout.VERTICAL
                            OpenCodeTranscript(this).append(message)
                        }
                    }
                )
            }
        }
        for (interrupted in listOf(true, false)) {
            val detail =
                if (interrupted) "Step interrupted" else "Connection interrupted: ECONNRESET"
            val error =
                JSONObject()
                    .put("message", detail)
                    .put("type", "provider.transport")
                    .put("status", 200)
            val marker =
                JSONObject()
                    .put("type", "idle")
                    .put("id", "idle_interrupt")
                    .put("time", JSONObject().put("created", 1))
                    .put("outcome", if (interrupted) "interrupted" else "failed")
                    .put("error", error)
            for ((index, message) in
                listOf(
                        JSONObject().put("type", "assistant").put("error", error),
                        marker,
                        JSONObject().put("type", "assistant").put("_factory_turn_marker", marker),
                    )
                    .withIndex()) {
                compose.runOnIdle { current.value = message }
                val heading =
                    context.getString(
                        if (interrupted) R.string.open_code_turn_interrupted
                        else if (index == 0) R.string.open_code_model_request_failed
                        else R.string.open_code_turn_failed
                    )
                val line = if (interrupted) heading else noticeLine(heading, detail)
                assertEquals(
                    Color(if (interrupted) FactoryStyle.MUTED else FactoryStyle.RED),
                    layout(line).layoutInput.style.color,
                )
                assertEquals(1, layout(line).lineCount)
                for (obsoleteLabel in listOf("OpenCode-Details", "OpenCode details")) {
                    compose.onNodeWithText(obsoleteLabel).assertDoesNotExist()
                }
                if (interrupted) {
                    compose.onNodeWithText(detail).assertDoesNotExist()
                    compose
                        .onNode(
                            hasText(heading) and
                                SemanticsMatcher.keyIsDefined(SemanticsActions.OnClick)
                        )
                        .assertDoesNotExist()
                } else {
                    compose.onNodeWithText(line).performClick()
                    compose
                        .onNodeWithText("type: provider.transport", substring = true)
                        .assertExists()
                    compose
                        .onNodeWithText(
                            context.getString(R.string.open_code_close_technical_details)
                        )
                        .performClick()
                }
                compose.runOnIdle { assertEquals(++expectedMounts, mountedMessages) }
            }
        }
    }

    @Test
    fun malformedRetryKeepsItsEntireOriginalPayloadAsTheVisiblePlainFallback() {
        val message =
            JSONObject(
                """{"type":"assistant","id":"msg_retry","retry":{"attempt":"2","at":1796677127832,"error":{"type":"provider.transport","message":"native message"}}}"""
            )
        lateinit var rows: LinearLayout
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        OpenCodeTranscript(this).append(message)
                    }
                }
            )
        }
        compose.runOnIdle {
            assertEquals(1, rows.childCount)
            assertEquals(
                message.toString(),
                (rows.getChildAt(0) as TranscriptPanelView).textBlocks().single(),
            )
        }
        compose.onNodeWithText(message.toString()).assertIsDisplayed()
    }

    private fun layout(text: String): TextLayoutResult {
        val result = mutableListOf<TextLayoutResult>()
        // The outcome footer can expose the same label as the notice heading.
        // Its content description identifies that separate status element.
        compose
            .onNode(
                hasText(text) and
                    SemanticsMatcher.keyNotDefined(SemanticsProperties.ContentDescription)
            )
            .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(result) }
        return result.single()
    }
}
