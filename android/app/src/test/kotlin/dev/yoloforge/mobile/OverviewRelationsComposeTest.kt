package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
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
class OverviewRelationsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun touchSelectionUsesDirectRelationsAndOffersAccessibleReordering() {
        val selected = mutableStateOf<String?>(null)
        val intents =
            listOf(
                OverviewRelationIntent("a", "Prerequisite", emptyList(), true, 1, 0),
                OverviewRelationIntent("b", "Selected", listOf("a"), true, 1, 1),
                OverviewRelationIntent("c", "Dependent", listOf("b"), true, 1, 2),
                OverviewRelationIntent("d", "Transitive", listOf("c"), true, 1, 3),
            )
        val moves = mutableListOf<Pair<String, String?>>()
        val labels =
            OverviewRelationsLabels(
                "Prerequisite",
                "Dependent",
                "Outside viewport",
                "Move up",
                "Move down",
                "Clear",
            )
        compose.setContent {
            YoloTheme {
                androidx.compose.foundation.layout.Column {
                    WorkCardScreen(
                        WorkCard(
                            title = "Card",
                            reference = "",
                            status = "Queued",
                            color = FactoryColors.BLUE,
                        ),
                        open = {},
                        inspect = { selected.value = "b" },
                    )
                    OverviewRelationsControls(
                        intents,
                        selected.value,
                        listOf("a", "b", "c", "d"),
                        setOf("b"),
                        true,
                        labels,
                        move = { id, before -> moves.add(id to before) },
                        close = { selected.value = null },
                    )
                }
            }
        }
        compose.onNodeWithText("Long press").assertDoesNotExist()
        compose.onNodeWithText("Move up").assertDoesNotExist()
        compose.onNodeWithContentDescription("Card").performTouchInput { longClick() }
        compose.onNodeWithText("Prerequisite: Prerequisite · Outside viewport").assertExists()
        compose.onNodeWithText("Dependent: Dependent · Outside viewport").assertExists()
        compose.onNodeWithText("Transitive", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Move up").assertIsEnabled().performClick()
        compose.onNodeWithText("Move down").assertIsEnabled().performClick()
        assertEquals(listOf("b" to "a", "b" to "d"), moves)
        compose.onNodeWithText("Clear").performClick()
        assertEquals(null, selected.value)
        compose.onNodeWithText("Move up").assertDoesNotExist()
        compose.onNodeWithText("Long press").assertDoesNotExist()
    }
}
