package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.sp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ConversationActivityComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun activityDetailsAndConcreteStatusAreShownWithoutAnyUserOrNetworkActions() {
        val state =
            mutableStateOf(
                ConversationActivityState(
                    "Warte auf Runner-Rückmeldung",
                    FactoryStyle.AMBER,
                    "Model · Runner",
                    true,
                    true,
                    true,
                )
            )
        compose.setContent { YoloTheme { ConversationActivityScreen(state.value) } }
        compose.onNodeWithContentDescription("OpenCode arbeitet").assertIsDisplayed()
        val status = layout("Warte auf Runner-Rückmeldung")
        val details = layout("Model · Runner")
        assertEquals(13.sp, status.layoutInput.style.fontSize)
        assertEquals(10.sp, details.layoutInput.style.fontSize)
        assertEquals(Color(FactoryStyle.AMBER), status.layoutInput.style.color)
        compose.runOnIdle {
            state.value =
                state.value.copy(
                    label = "Antwort erforderlich",
                    color = FactoryStyle.PURPLE,
                    working = false,
                )
        }
        compose.onNodeWithContentDescription("OpenCode arbeitet").assertDoesNotExist()
        compose.onNodeWithText("Antwort erforderlich").assertIsDisplayed()
        assertEquals(
            Color(FactoryStyle.PURPLE),
            layout("Antwort erforderlich").layoutInput.style.color,
        )
    }

    @Test
    fun hiddenStatusAndInterruptConfirmationDoNotLeaveAWorkingAccessibilityIndicator() {
        val state =
            mutableStateOf(
                ConversationActivityState(
                    "internal label",
                    FactoryStyle.BLUE,
                    "",
                    false,
                    false,
                    false,
                )
            )
        compose.setContent { YoloTheme { ConversationActivityScreen(state.value) } }
        compose.onNodeWithText("internal label").assertDoesNotExist()
        compose.onNodeWithContentDescription("OpenCode arbeitet").assertDoesNotExist()
        compose.runOnIdle {
            state.value =
                ConversationActivityState(
                    "Zum Unterbrechen erneut Escape drücken",
                    FactoryStyle.PURPLE,
                    "",
                    true,
                    false,
                    true,
                )
        }
        compose.onNodeWithText("Zum Unterbrechen erneut Escape drücken").assertIsDisplayed()
        compose.onNodeWithContentDescription("OpenCode arbeitet").assertDoesNotExist()
    }

    private fun layout(text: String): TextLayoutResult {
        val result = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(text).performSemanticsAction(SemanticsActions.GetTextLayoutResult) {
            it(result)
        }
        return result.single()
    }
}
