package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class IntentHistoryComposerTest {
    @get:Rule val compose = createComposeRule()

    private fun label(id: Int) =
        InstrumentationRegistry.getInstrumentation().targetContext.getString(id)

    @Test
    fun phaseChangesRetainAnEditableDraftAndLockOnlySubmission() {
        val mode = mutableStateOf(IntentHistoryPolicy.Mode.SUPPLEMENT)
        val text = ComposerTextState("Original draft")
        val sent = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                val blocked =
                    if (mode.value == IntentHistoryPolicy.Mode.LOCKED) "Review läuft" else null
                val state =
                    IntentHistoryPolicy.composer(
                        ComposerUiState(deliveryMenu = true),
                        mode.value,
                        blocked,
                    )
                Column {
                    ComposerBody(
                        AndroidComposerPlatform,
                        text.field,
                        state,
                        remember { FocusRequester() },
                        0,
                        {},
                        { sent.add(it) },
                        {},
                        {},
                        {},
                    )
                    ComposerActions(AndroidComposerPlatform, state, { sent.add(it) }, {})
                }
            }
        }
        val input = compose.onNodeWithContentDescription("OpenCode-Prompt")
        input.performTextReplacement("One persistent Intent draft")
        compose.onNodeWithText("Ergänzen").performClick()
        compose.runOnIdle {
            assertEquals(listOf("steer"), sent)
            mode.value = IntentHistoryPolicy.Mode.LOCKED
        }
        compose.onNodeWithContentDescription("Prompt senden").assertIsNotEnabled()
        compose
            .onNodeWithContentDescription(label(R.string.prompt_delivery_action))
            .assertDoesNotExist()
        input.performTextReplacement("Editable during review")
        compose.runOnIdle {
            assertEquals("Editable during review", text.text())
            mode.value = IntentHistoryPolicy.Mode.REWORK
        }
        compose.onNodeWithText("Nacharbeit anfordern").performClick()
        compose.runOnIdle {
            assertEquals("Editable during review", text.text())
            assertEquals(listOf("steer", "queue"), sent)
        }
    }

    @Test
    fun implementationOffersOnlyNextStepAndExplicitImmediateInterruption() {
        val sent = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                ComposerActions(
                    AndroidComposerPlatform,
                    IntentHistoryPolicy.composer(
                        ComposerUiState(deliveryMenu = true),
                        IntentHistoryPolicy.Mode.INTERJECT,
                        null,
                    ),
                    { sent.add(it) },
                    {},
                )
            }
        }
        compose.onNodeWithText("Reinrufen").performClick()
        compose.onNodeWithContentDescription(label(R.string.prompt_delivery_action)).performClick()
        compose.onNodeWithText(label(R.string.prompt_delivery_queue)).assertDoesNotExist()
        compose.onNodeWithText(label(R.string.prompt_delivery_steer)).assertExists()
        compose.onNodeWithText(label(R.string.prompt_delivery_interrupt_now)).performClick()
        compose.runOnIdle { assertEquals(listOf("steer", "interrupt"), sent) }
    }
}
