package dev.yoloforge.mobile

import androidx.compose.ui.res.painterResource
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class IntentDependencyComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun searchPreservesSelectionAndCyclesCannotBeSelected() {
        var saved: List<String>? = null
        val rows =
            listOf(
                DependencyOption("self", "TEST-1 · Selbstbezug", true),
                DependencyOption("one", "TEST-2 · Fenster"),
                DependencyOption("two", "TEST-3 · Türen"),
            )
        compose.setContent {
            YoloTheme {
                DependencyPickerScreen(
                    rows,
                    listOf("two"),
                    painterResource(R.drawable.ic_magnifying_glass),
                    save = { saved = it },
                    close = {},
                )
            }
        }
        compose.onNodeWithText("TEST-1 · Selbstbezug").assertIsNotEnabled()
        compose.onNodeWithText("TEST-2 · Fenster").performClick()
        compose.onNodeWithText("Abhängigkeiten suchen").performTextReplacement("Fenster")
        compose.onNodeWithText("TEST-3 · Türen").assertDoesNotExist()
        compose.onNodeWithText("Übernehmen").performClick()
        compose.runOnIdle { assertEquals(listOf("two", "one"), saved) }
    }

    @Test
    fun dependenciesRemainReadableWhenEditingIsUnavailable() {
        var opened = ""
        compose.setContent {
            YoloTheme {
                DependencyDetailsScreen(
                    listOf(DependencyOption("one", "TEST-2 · Fenster")),
                    editable = false,
                    open = { opened = it },
                    edit = { error("Editing must not be possible") },
                    close = {},
                )
            }
        }
        compose.onNodeWithText("Bearbeiten").assertIsNotEnabled()
        compose.onNodeWithText("TEST-2 · Fenster").performClick()
        compose.runOnIdle { assertEquals("one", opened) }
    }

    @Test
    fun emptyDependenciesStillOfferEditingAndPillsCanBeRemoved() {
        var edits = 0
        var removed = ""
        compose.setContent {
            YoloTheme {
                androidx.compose.foundation.layout.Column {
                    DependencyDetailsScreen(
                        emptyList(),
                        editable = true,
                        open = {},
                        edit = { edits++ },
                        close = {},
                    )
                    DependencyChipsScreen(mapOf("one" to "TEST-2")) { removed = it }
                }
            }
        }
        compose.onNodeWithText("Keine").assertExists()
        compose.onNodeWithText("Bearbeiten").performClick()
        compose.onNodeWithText("TEST-2 ×").performClick()
        compose.runOnIdle {
            assertEquals(1, edits)
            assertEquals("one", removed)
        }
    }
}
