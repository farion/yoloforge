package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptPromptComposeTest {
    @get:Rule val compose = createComposeRule()
    private val context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun imageOnlySubmittedPromptKeepsMarkerAttachmentAndOnlyExplicitPreviewEventsTogether() {
        val image = JSONObject().put("name", "Screenshot").put("data", "")
        val content = SubmittedPromptContent.create(listOf(image), listOf("notes.txt"), null, null)
        val width = mutableStateOf(220)
        val calls = mutableListOf<Int>()
        lateinit var rows: LinearLayout
        compose.setContent {
            Box(Modifier.width(width.value.dp)) {
                AndroidView(
                    factory = { owner ->
                        LinearLayout(owner).apply {
                            orientation = LinearLayout.VERTICAL
                            rows = this
                            OpenCodeTranscript(this)
                                .submittedPrompt("", FactoryStyle.MUTED, content, calls::add, null)
                        }
                    }
                )
            }
        }
        compose.onNodeWithContentDescription("Bild vergrößern: Screenshot").assertIsDisplayed()
        compose.onNodeWithContentDescription("Bild entfernen: Screenshot").assertDoesNotExist()
        compose.onNodeWithContentDescription("Datei entfernen: notes.txt").assertDoesNotExist()
        compose.onNodeWithText("notes.txt").assertIsDisplayed()
        compose.runOnIdle {
            assertEquals(1, rows.childCount)
            assertTrue(calls.isEmpty())
            width.value = 600
        }
        val pixels = compose.onNodeWithTag("transcript-prompt").captureToImage().toPixelMap()
        assertEquals(Color(FactoryStyle.MUTED), pixels[0, pixels.height / 2])
        val markerWidth = FactoryStyle.dp(context, 6)
        assertEquals(Color(FactoryStyle.MUTED), pixels[markerWidth - 1, pixels.height / 2])
        assertEquals(Color(FactoryStyle.CELL), pixels[markerWidth, pixels.height / 2])
        assertEquals(Color(FactoryStyle.CELL), pixels[pixels.width - 1, pixels.height / 2])
        compose.onNodeWithContentDescription("Bild vergrößern: Screenshot").performClick()
        compose.runOnIdle { assertEquals(listOf(0), calls) }
    }

    @Test
    fun submittedDeliveryOnlyWritesWhenAnEnabledActionIsExplicitlyClicked() {
        val delivery =
            JSONObject()
                .put("actual", "queue")
                .put("prompt_request_id", "original")
                .put("operation_id", "original")
                .put("error", "Original delivery error")
        val content = SubmittedPromptContent.create(emptyList(), listOf("file.txt"), delivery, null)
        val calls = mutableListOf<String>()
        val prompt =
            TranscriptPromptUi.create("Submitted prompt", "", false, FactoryStyle.BLUE, content)
        compose.setContent {
            YoloTheme { TranscriptPromptScreen(prompt, false, {}, null, {}, calls::add) }
        }
        compose.onNodeWithText("Original delivery error").assertIsDisplayed()
        compose.onNodeWithText("file.txt").assertIsDisplayed()
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        compose
            .onNodeWithContentDescription(context.getString(R.string.prompt_delivery_steer))
            .performClick()
        compose.runOnIdle { assertEquals(listOf("steer"), calls) }
    }

    @Test
    fun deliveryReplacesActionsInPlaceUntilFactoryAndRunnerRespond() {
        val feedback = DeliveryFeedback()
        val state =
            JSONObject()
                .put("actual", "steer")
                .put("prompt_request_id", "p")
                .put("operation_id", "p")
        val content =
            mutableStateOf(
                SubmittedPromptContent.create(
                    emptyList(),
                    emptyList(),
                    state,
                    null,
                    feedback = feedback,
                )
            )
        val body = JSONObject().put("prompt_request_id", "p").put("request_id", "op")
        val action = context.getString(R.string.prompt_delivery_queue)
        val sending = context.getString(R.string.delivery_queuing)
        val accepted = context.getString(R.string.delivery_queued)
        compose.setContent {
            YoloTheme {
                SubmittedPromptScreen(content.value, {}) {
                    feedback.begin("p", DeliveryAttempt("p", "op", it))
                }
            }
        }
        compose.onNodeWithContentDescription(action).performClick()
        compose.onNodeWithText(sending).assertIsDisplayed()
        compose.onNodeWithContentDescription(action).assertDoesNotExist()
        compose.onNodeWithText(accepted).assertDoesNotExist()
        compose.runOnIdle { feedback.update(body, DeliveryPhase.Failed) }
        compose.onNodeWithText(context.getString(R.string.delivery_retry)).performClick()
        compose.onNodeWithText(sending).assertIsDisplayed()
        compose.runOnIdle { feedback.update(body, DeliveryPhase.Accepted) }
        compose.onNodeWithText(accepted).assertIsDisplayed()
        compose.runOnIdle {
            feedback.observe(state.put("actual", "queue").put("operation_id", "op"))
            content.value =
                SubmittedPromptContent.create(
                    emptyList(),
                    emptyList(),
                    state,
                    null,
                    feedback = feedback,
                )
        }
        compose.onNodeWithText(accepted).assertDoesNotExist()
        compose.onNodeWithContentDescription(action).assertDoesNotExist()
        compose.onNodeWithText(context.getString(R.string.prompt_mode_queue)).assertIsDisplayed()
    }

    @Test
    fun pendingAndOfflineActionsRemainDisabledAndExposeTheirReason() {
        val snapshot =
            mutableStateOf(
                SubmittedPromptContent.create(
                    emptyList(),
                    emptyList(),
                    JSONObject().put("actual", "queue").put("pending", true),
                    "offline",
                )
            )
        var actions = 0
        compose.setContent {
            YoloTheme { SubmittedPromptScreen(snapshot.value, {}, { actions++ }) }
        }
        val label = context.getString(R.string.prompt_delivery_cancel)
        compose.onNodeWithContentDescription(label).assertIsNotEnabled()
        compose
            .onNodeWithContentDescription(label)
            .assert(
                SemanticsMatcher.expectValue(
                    SemanticsProperties.StateDescription,
                    context.getString(R.string.prompt_delivery_pending),
                )
            )
        compose.runOnIdle {
            snapshot.value =
                SubmittedPromptContent.create(
                    emptyList(),
                    emptyList(),
                    JSONObject().put("actual", "queue"),
                    "offline",
                )
        }
        compose.onNodeWithContentDescription(label).assertIsNotEnabled()
        compose
            .onNodeWithContentDescription(label)
            .assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "offline"))
        compose.runOnIdle { assertEquals(0, actions) }
    }

    @Test
    fun factoryExpansionKeepsOriginalAnchorAndSavedKeyWithoutHidingUserOrUnknownContent() {
        val saved = mutableSetOf("unrelated")
        lateinit var rows: LinearLayout
        lateinit var prompt: TranscriptPromptView
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        val spec =
                            JSONObject()
                                .put("prompt", "Original\n\nFactory instructions")
                                .put("user_prompt", "Original")
                        OpenCodeTranscript(this, spec, saved)
                            .append(
                                JSONObject()
                                    .put("type", "user")
                                    .put("text", "Original\n\nFactory instructions"),
                                "native-user",
                            )
                        prompt = getChildAt(0) as TranscriptPromptView
                    }
                }
            )
        }
        compose.onNodeWithText("Original").assertIsDisplayed()
        compose
            .onNodeWithContentDescription(
                "${context.getString(R.string.prompt_additional_instructions)} · ausklappen"
            )
            .performClick()
        compose.onNodeWithText("Factory instructions", substring = true).assertIsDisplayed()
        compose.runOnIdle {
            assertEquals("message/native-user/0", prompt.tag)
            assertEquals(setOf("unrelated", "message/native-user/0"), saved)
            assertTrue(prompt.factoryOpen())
            assertEquals(
                "Original",
                TranscriptPreviewCollector.lines(prompt).last().text.toString(),
            )
        }
        compose
            .onNodeWithContentDescription(
                "${context.getString(R.string.prompt_additional_instructions)} · einklappen"
            )
            .performClick()
        compose.runOnIdle { assertEquals(setOf("unrelated"), saved) }
        compose.onNodeWithText("Factory instructions", substring = true).assertDoesNotExist()
    }

    @Test
    fun conflictRequestShowsItsPurposeAndExpandsTheUnchangedPromptFromMessageMetadata() {
        val source =
            "Resolve the Git conflict for this Factory integration in the isolated worktree.\nPinned base and source."
        val spec = JSONObject().put("role", "merger").put("user_prompt", "").put("prompt", source)
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        OpenCodeTranscript(this)
                            .append(
                                JSONObject().put("type", "user").put("text", source),
                                "conflict",
                                emptyList(),
                                TranscriptPrompt.Metadata.from(spec),
                            )
                    }
                }
            )
        }
        compose
            .onNodeWithText(context.getString(R.string.factory_purpose_conflict))
            .assertIsDisplayed()
        compose
            .onNodeWithText(context.getString(R.string.factory_order_prompt))
            .assertDoesNotExist()
        compose.onNodeWithText(source).assertDoesNotExist()
        compose
            .onNodeWithContentDescription(
                context.getString(R.string.factory_full_request) + " · ausklappen"
            )
            .performClick()
        compose.onNodeWithText(source).assertIsDisplayed()
    }

    @Test
    fun factoryOrderKeepsItsPetrolMarkerOnTheLeftRatherThanTheHandoffEdge() {
        val prompt =
            TranscriptPromptUi.create(
                "",
                "Factory-only instructions",
                true,
                FactoryStyle.PETROL,
                null,
            )
        compose.setContent { YoloTheme { TranscriptPromptScreen(prompt, false, {}, null, {}, {}) } }
        compose.onNodeWithText("Factory-only instructions").assertIsDisplayed()
        compose
            .onNodeWithContentDescription(
                context.getString(R.string.factory_full_request) + " · ausklappen"
            )
            .assertIsDisplayed()
        val pixels = compose.onNodeWithTag("transcript-prompt").captureToImage().toPixelMap()
        assertEquals(Color(FactoryStyle.PETROL), pixels[0, pixels.height / 2])
        assertEquals(
            Color(FactoryStyle.FACTORY_BACKGROUND),
            pixels[pixels.width - 1, pixels.height / 2],
        )
    }
}
