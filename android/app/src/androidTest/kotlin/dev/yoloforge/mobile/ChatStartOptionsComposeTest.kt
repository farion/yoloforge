package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ChatStartOptionsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun labelsSelectionsAndMcpActionStayUsableOnNarrowScreensWithLargeFont() {
        val state = mutableStateOf(ChatStartOptionsUiState(
            listOf("Laptop", "Desktop"), 0, false, listOf("Default Modell", "Anderes Modell"), 0,
        ))
        val calls = mutableListOf<String>()
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, 1.5f)) {
                Box(Modifier.width(240.dp)) {
                    YoloTheme {
                        ChatStartOptionsScreen(state.value,
                            { state.value = state.value.copy(runner = it); calls.add("runner:$it") },
                            { state.value = state.value.copy(model = it); calls.add("model:$it") },
                            { calls.add("mcps") },
                        )
                    }
                }
            }
        }
        compose.onNodeWithText("Runner").assertIsDisplayed()
        compose.onNodeWithText("Modell").assertIsDisplayed()
        compose.onNodeWithText("MCPs").assertIsDisplayed()
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        compose.onNodeWithContentDescription("Runner").performClick()
        compose.onNodeWithText("Desktop").performClick()
        compose.onNodeWithText("Desktop").assertIsDisplayed()
        compose.onNodeWithContentDescription("Modell").performClick()
        compose.onNodeWithText("Anderes Modell").performClick()
        compose.onNodeWithContentDescription("MCPs").performClick()
        compose.runOnIdle { assertEquals(listOf("runner:1", "model:1", "mcps"), calls) }
    }

    @Test
    fun factoryRunnerRemainsVisiblyLabelledWithoutAnEditableRunnerPicker() {
        compose.setContent {
            YoloTheme {
                ChatStartOptionsScreen(
                    ChatStartOptionsUiState(listOf("Factory"), 0, true, listOf("Default Modell"), 0),
                    { fail("Fixed runner changed") }, { fail("Model changed without click") }, {},
                )
            }
        }
        compose.onNodeWithText("Runner").assertIsDisplayed()
        compose.onNodeWithText("Factory").assertIsDisplayed()
        compose.onNodeWithContentDescription("Runner").assertDoesNotExist()
    }
}
