package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.core.view.drawToBitmap
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class OverviewRelationsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun relationHighlightUsesSubtleFillsWithoutBrightCardBorders() {
        val background = Color(0xff141820)
        var view: android.view.View? = null
        val intents =
            listOf(
                OverviewRelationIntent("a", "Selected", listOf("b"), true, 1, 0),
                OverviewRelationIntent("b", "Prerequisite", emptyList(), true, 1, 0),
            )
        compose.setContent {
            view = LocalView.current
            Box(Modifier.size(240.dp).background(background)) {
                OverviewRelationsCanvas(
                    intents,
                    "a",
                    mapOf("a" to Rect(20f, 40f, 120f, 100f), "b" to Rect(20f, 140f, 120f, 200f)),
                )
            }
        }
        compose.runOnIdle {
            val bitmap = requireNotNull(view).drawToBitmap()
            assertEquals(background, Color(bitmap.getPixel(17, 70)))
            assertEquals(background, Color(bitmap.getPixel(19, 170)))
            assertTrue(Color(bitmap.getPixel(50, 70)).red > Color(bitmap.getPixel(50, 170)).red)
            assertTrue(Color(bitmap.getPixel(50, 170)).red > background.red)
        }
    }

    @Test
    fun touchSelectionUsesDirectRelationsAndOffersAccessibleReordering() {
        val selected = mutableStateOf<String?>(null)
        fun row(id: String, title: String, parents: List<String> = emptyList()) =
            JSONObject()
                .put("id", id)
                .put("project_id", "project")
                .put("title", title)
                .put("status", "backlog")
                .put("depends_on", JSONArray(parents))
        val view =
            ApiView(
                JSONObject()
                    .put(
                        "rows",
                        JSONArray()
                            .put(row("a", "Prerequisite"))
                            .put(row("b", "Selected", listOf("a", "outside")))
                            .put(row("c", "Dependent", listOf("b")))
                            .put(row("d", "Transitive", listOf("c"))),
                    )
                    .put(
                        "snapshot",
                        JSONObject()
                            .put(
                                "intent_archive_context",
                                JSONArray()
                                    .put(
                                        row("outside", "Second prerequisite").put("status", "done")
                                    ),
                            ),
                    ),
                JSONObject().put("view", "overview"),
            )
        val intents = overviewRelationIntents(view.flow(), "project")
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
        compose
            .onNodeWithText("Prerequisite: Second prerequisite · Outside viewport")
            .assertExists()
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
