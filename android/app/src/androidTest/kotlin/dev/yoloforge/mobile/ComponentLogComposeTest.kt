package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ComponentLogComposeTest {
    @get:Rule val compose = createComposeRule()

    private fun state(online: Boolean = true, loading: Boolean = false) =
        ComponentLogUiState(
            listOf(
                ComponentLog.Source("", "Alle Komponenten"),
                ComponentLog.Source("GUI", "GUI"),
                ComponentLog.Source("Factory", "Factory"),
            ),
            "",
            (40 downTo 1).map {
                ComponentLog.Entry(0, "Factory", "entry-$it", it.toLong(), "factory.event")
            },
            online,
            loading,
        )

    @Composable
    private fun LogConsole(state: ComponentLogUiState, select: (String) -> Unit = {}) {
        YoloTheme {
            Box(Modifier.height(400.dp)) {
                ComponentLogScreen(state, Long::toString, { SkeletonScreen(it) }, select)
            }
        }
    }

    @Test
    fun initialViewShowsNewestAtBottomAndRecompositionKeepsSelection() {
        var state by mutableStateOf(state())
        val selected = ArrayList<String>()
        compose.setContent { LogConsole(state, selected::add) }
        compose.onNodeWithText("entry-40", substring = true).assertIsDisplayed()
        val newest =
            compose
                .onNodeWithText("entry-40", substring = true)
                .fetchSemanticsNode()
                .positionInRoot
                .y
        val previous =
            compose
                .onNodeWithText("entry-39", substring = true)
                .fetchSemanticsNode()
                .positionInRoot
                .y
        assertTrue(newest > previous)
        compose.runOnIdle { state = state.copy(online = false) }
        compose.onNodeWithText("entry-40", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Ältere Einträge laden").assertDoesNotExist()
        compose.runOnIdle { assertTrue(selected.isEmpty()) }
    }

    @Test
    fun sourceSelectionIsExplicitAndNewestInsertionsPreserveTheScrolledRowAndOffset() {
        var state by mutableStateOf(state())
        val selected = ArrayList<String>()
        compose.setContent { LogConsole(state, selected::add) }
        compose.onNodeWithTag("component-log-rows").performScrollToIndex(10)
        val before =
            compose
                .onNodeWithText("entry-30", substring = true)
                .fetchSemanticsNode()
                .positionInRoot
                .y
        compose.runOnIdle {
            state =
                state.copy(
                    rows =
                        listOf(ComponentLog.Entry(0, "GUI", "local-40", 40, "log.message")) +
                            state.rows
                )
        }
        val after =
            compose
                .onNodeWithText("entry-30", substring = true)
                .fetchSemanticsNode()
                .positionInRoot
                .y
        assertEquals(before, after, 1f)
        compose.onNodeWithTag("component-log-rows").performScrollToIndex(0)
        compose.onNodeWithText("local-40", substring = true).assertIsDisplayed()
        compose.onNodeWithText("entry-40", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Alle Komponenten").performClick()
        compose.onNodeWithText("GUI").performClick()
        compose.runOnIdle { assertEquals(listOf("GUI"), selected) }
    }

    @Test
    fun bottomFollowsNewRowsIncludingRowsTallerThanTheViewport() {
        var state by mutableStateOf(state())
        compose.setContent { LogConsole(state) }
        compose.runOnIdle {
            state =
                state.copy(
                    rows =
                        listOf(
                            ComponentLog.Entry(
                                0,
                                "Factory",
                                "new\n".repeat(80) + "tail",
                                41,
                                "factory.event",
                            )
                        ) + state.rows
                )
        }
        val tail =
            compose
                .onNodeWithText("tail", substring = true)
                .fetchSemanticsNode()
                .boundsInRoot
                .bottom
        val bottom =
            compose.onNodeWithTag("component-log-rows").fetchSemanticsNode().boundsInRoot.bottom
        assertTrue(tail <= bottom)
        assertTrue(bottom - tail < 40f)
    }

    @Test
    fun delayedFirstLoadAndSourceChangeStartAtBottom() {
        var state by mutableStateOf(state().copy(rows = emptyList(), loading = true))
        compose.setContent { LogConsole(state) }
        compose.runOnIdle { state = state() }
        compose.onNodeWithText("entry-40", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("component-log-rows").performScrollToIndex(20)
        compose.runOnIdle { state = state.copy(selected = "GUI") }
        compose.onNodeWithText("entry-40", substring = true).assertIsDisplayed()
    }

    @Test
    fun loadingOlderRowsKeepsReadingPositionAndReturningToBottomResumesFollowing() {
        var state by mutableStateOf(state())
        compose.setContent { LogConsole(state) }
        compose.onNodeWithTag("component-log-rows").performScrollToIndex(20)
        val before =
            compose
                .onNodeWithText("entry-20", substring = true)
                .fetchSemanticsNode()
                .positionInRoot
                .y
        compose.runOnIdle {
            state =
                state.copy(
                    rows =
                        state.rows + ComponentLog.Entry(0, "Factory", "older", 0, "factory.event")
                )
        }
        assertEquals(
            before,
            compose
                .onNodeWithText("entry-20", substring = true)
                .fetchSemanticsNode()
                .positionInRoot
                .y,
            1f,
        )
        compose.onNodeWithTag("component-log-rows").performScrollToIndex(0)
        compose.runOnIdle {
            state =
                state.copy(
                    rows =
                        listOf(ComponentLog.Entry(0, "Factory", "new", 41, "factory.event")) +
                            state.rows
                )
        }
        compose.onNodeWithText("new", substring = true).assertIsDisplayed()
    }
}
