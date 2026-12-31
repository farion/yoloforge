package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class QuestionReplyComposeTest {
    @get:Rule val compose = createComposeRule()

    private class Events : QuestionReplyEvents {
        val calls = mutableListOf<String>()

        override fun togglePrompt(version: String) {
            calls.add("toggle:$version")
        }

        override fun selectTab(version: String, index: Int) {
            calls.add("tab:$version:$index")
        }

        override fun selectOption(version: String, value: String, custom: Boolean) {
            calls.add("option:$version:$value:$custom")
        }
    }

    private fun state(locked: Boolean = false) =
        QuestionReplyUiState(
            "question:1",
            0,
            emptyList(),
            null,
            "Welche Variante?\nVollständiger Kontext",
            listOf(
                QuestionReplyUiState.Option("now", "Zeitnah umsetzen", false, false),
                QuestionReplyUiState.Option("", "Eigene Antwort", false, true),
            ),
            false,
            locked,
            true,
            false,
        )

    @Test
    fun fullQuestionAndOptionsRemainVisibleAndRecompositionNeverSubmits() {
        val events = Events()
        val state = mutableStateOf(state())
        compose.setContent { YoloTheme { QuestionReplyScreen(state.value, events) } }
        compose.onNodeWithText("Welche Variante?\nVollständiger Kontext").assertIsDisplayed()
        compose.onNodeWithText("Eigene Antwort").performClick()
        assertEquals(listOf("option:question:1::true"), events.calls)
        compose.runOnIdle { state.value = state.value.copy(locked = true) }
        compose.onNodeWithText("Zeitnah umsetzen").assertIsNotEnabled()
        assertEquals(1, events.calls.size)
    }

    @Test
    fun switchingToPromptIsExplicitAndCarriesQuestionRevision() {
        val events = Events()
        compose.setContent { YoloTheme { QuestionReplyScreen(state(), events) } }
        assertTrue(events.calls.isEmpty())
        compose.onNodeWithText("Prompt schreiben").performClick()
        assertEquals(listOf("toggle:question:1"), events.calls)
    }

    @Test
    fun reviewPreservesCompleteAnswerPreviews() {
        val events = Events()
        compose.setContent {
            YoloTheme {
                QuestionReplyScreen(
                    state()
                        .copy(
                            promptToggle = false,
                            heading = "",
                            options = emptyList(),
                            review =
                                listOf(
                                    "Auswahl: Erste Zeile\nWeitere Details",
                                    "Optional: Keine Antwort",
                                ),
                        ),
                    events,
                )
            }
        }
        compose.onNodeWithText("Auswahl: Erste Zeile\nWeitere Details").assertIsDisplayed()
        compose.onNodeWithText("Optional: Keine Antwort").assertIsDisplayed()
        assertTrue(events.calls.isEmpty())
    }
}
