package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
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
        val state =
            mutableStateOf(
                ChatStartOptionsUiState(
                    listOf("Laptop", "Desktop"),
                    0,
                    false,
                    listOf("Default Modell", "Anderes Modell"),
                    0,
                    reasonings = listOf("Erben", "Hoch"),
                    reasoningEnabled = true,
                )
            )
        val calls = mutableListOf<String>()
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, 1.5f)) {
                Box(Modifier.width(240.dp)) {
                    YoloTheme {
                        ChatStartOptionsScreen(
                            state.value,
                            {
                                state.value = state.value.copy(runner = it)
                                calls.add("runner:$it")
                            },
                            {
                                state.value = state.value.copy(model = it)
                                calls.add("model:$it")
                            },
                            { calls.add("mcps") },
                            {
                                state.value = state.value.copy(reasoning = it)
                                calls.add("reasoning:$it")
                            },
                        )
                    }
                }
            }
        }
        compose.onNodeWithContentDescription("Runner").assertIsDisplayed()
        compose.onNodeWithContentDescription("Modell").assertIsDisplayed()
        compose.onNodeWithText("MCPs").assertIsDisplayed()
        val runner =
            compose.onNodeWithContentDescription("Runner").fetchSemanticsNode().boundsInRoot
        val model = compose.onNodeWithContentDescription("Modell").fetchSemanticsNode().boundsInRoot
        val reasoning =
            compose.onNodeWithContentDescription("Reasoning").fetchSemanticsNode().boundsInRoot
        val mcps = compose.onNodeWithContentDescription("MCPs").fetchSemanticsNode().boundsInRoot
        val gap = with(compose.density) { 8.dp.toPx() }
        assertEquals(gap, model.top - runner.bottom, 1f)
        assertEquals(gap, reasoning.top - model.bottom, 1f)
        assertEquals(gap, mcps.top - reasoning.bottom, 1f)
        assertEquals(runner.left, mcps.left, 1f)
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        compose.onNodeWithContentDescription("Runner").performClick()
        compose.onNodeWithText("Desktop").performClick()
        compose.onNodeWithText("Desktop").assertIsDisplayed()
        compose.onNodeWithContentDescription("Modell").performClick()
        compose.onNodeWithText("Anderes Modell").performClick()
        compose.onNodeWithContentDescription("Reasoning").performClick()
        compose.onNodeWithText("Hoch").performClick()
        compose.onNodeWithText("Hoch").assertIsDisplayed()
        compose.onNodeWithContentDescription("MCPs").performClick()
        compose.runOnIdle {
            assertEquals(listOf("runner:1", "model:1", "reasoning:1", "mcps"), calls)
        }
    }

    @Test
    fun factoryRunnerRemainsVisiblyLabelledWithoutAnEditableRunnerPicker() {
        compose.setContent {
            YoloTheme {
                ChatStartOptionsScreen(
                    ChatStartOptionsUiState(
                        listOf("Factory"),
                        0,
                        true,
                        listOf("Default Modell"),
                        0,
                    ),
                    { fail("Fixed runner changed") },
                    { fail("Model changed without click") },
                    {},
                )
            }
        }
        compose.onNodeWithText("Runner: Factory").assertIsDisplayed()
        compose.onNodeWithContentDescription("Runner").assertDoesNotExist()
        compose.onNodeWithContentDescription("Reasoning").assertIsNotEnabled()
    }

    @Test
    fun desktopWidthKeepsAllFourControlsInOneCompactRow() {
        compose.setContent {
            Box(Modifier.requiredWidth(560.dp)) {
                YoloTheme {
                    ChatStartOptionsScreen(
                        ChatStartOptionsUiState(
                            listOf("Laptop"),
                            0,
                            false,
                            listOf("Default Modell"),
                            0,
                        ),
                        {},
                        {},
                        {},
                    )
                }
            }
        }
        val controls =
            listOf("Runner", "Modell", "Reasoning", "MCPs").map {
                compose.onNodeWithContentDescription(it).getUnclippedBoundsInRoot()
            }
        for ((left, right) in controls.zipWithNext()) {
            assertEquals(left.top.value, right.top.value, 1f)
            assertEquals(8f, (right.left - left.right).value, 1f)
        }
    }
}
