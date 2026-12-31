package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ProjectFactoryMenuComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun openingAndDismissingIsReadOnlyAndOnlyTheTwoRequestedActionsExist() {
        var pauses = 0
        var usages = 0
        compose.setContent {
            YoloTheme {
                ProjectFactoryMenuScreen(
                    ProjectFactoryMenuState(true, false, true),
                    { true },
                    { pauses++ },
                    { usages++ },
                )
            }
        }
        compose.onNodeWithContentDescription("Factory-Menü").performClick()
        compose.onNodeWithText("Projekt pausieren").assertIsDisplayed()
        compose.onNodeWithText("Verbrauch").assertIsDisplayed()
        for (label in listOf("Verlauf", "Projekteinstellungen", "Factory-Einstellungen")) compose
            .onNodeWithText(label)
            .assertDoesNotExist()
        InstrumentationRegistry.getInstrumentation()
            .sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
        compose.onNodeWithText("Projekt pausieren").assertDoesNotExist()
        compose.runOnIdle {
            assertEquals(0, pauses)
            assertEquals(0, usages)
        }
        compose.onNodeWithContentDescription("Factory-Menü").performClick()
        compose.onNodeWithText("Verbrauch").performClick()
        compose.onNodeWithText("Verbrauch").assertDoesNotExist()
        compose.runOnIdle {
            assertEquals(0, pauses)
            assertEquals(1, usages)
        }
        compose.onNodeWithContentDescription("Factory-Menü").performClick()
        compose.onNodeWithText("Projekt pausieren").performClick()
        compose.runOnIdle {
            assertEquals(1, pauses)
            assertEquals(1, usages)
        }
    }

    @Test
    fun openMenuUpdatesPauseStateAndConnectionWithoutPerformingActions() {
        val state = mutableStateOf(ProjectFactoryMenuState(true, false, true))
        var pauses = 0
        var usages = 0
        compose.setContent {
            YoloTheme {
                ProjectFactoryMenuScreen(state.value, { true }, { pauses++ }, { usages++ })
            }
        }
        compose.onNodeWithContentDescription("Factory-Menü").performClick()
        compose.runOnIdle { state.value = state.value.copy(paused = true, online = false) }
        compose.onNodeWithText("Projekt pausieren").assertDoesNotExist()
        compose.onNodeWithText("Projekt fortsetzen").assertIsNotEnabled()
        compose.onNodeWithText("Verbrauch").assertIsNotEnabled()
        compose.runOnIdle { state.value = state.value.copy(online = true) }
        compose.onNodeWithText("Projekt fortsetzen").assertIsEnabled().performClick()
        compose.runOnIdle {
            assertEquals(1, pauses)
            assertEquals(0, usages)
        }
        compose.onNodeWithContentDescription("Factory-Menü").performClick()
        compose.runOnIdle { state.value = state.value.copy(hasProject = false) }
        compose.onNodeWithText("Projekt fortsetzen").assertIsNotEnabled()
        compose.onNodeWithText("Verbrauch").assertIsNotEnabled()
    }

    @Test
    fun cachedMenuActionsCannotBypassNewConnectionBlockers() {
        lateinit var view: ProjectFactoryMenuView
        var calls = 0
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ProjectFactoryMenuView(context).also {
                        view = it
                        it.state = ProjectFactoryMenuState(true, false, true)
                        it.pause = { calls++ }
                        it.usage = { calls++ }
                    }
                }
            )
        }
        compose.onNodeWithContentDescription("Factory-Menü").performClick()
        val pause =
            requireNotNull(
                compose
                    .onNodeWithText("Projekt pausieren")
                    .fetchSemanticsNode()
                    .config[SemanticsActions.OnClick]
                    .action
            )
        val usage =
            requireNotNull(
                compose
                    .onNodeWithText("Verbrauch")
                    .fetchSemanticsNode()
                    .config[SemanticsActions.OnClick]
                    .action
            )
        compose.runOnIdle {
            view.state = view.state.copy(online = false)
            pause()
            usage()
            assertEquals(0, calls)
        }
    }
}
