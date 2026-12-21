package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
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

    private fun state(online: Boolean = true, loading: Boolean = false) = ComponentLogUiState(
        listOf(ComponentLog.Source("", "Alle Komponenten"), ComponentLog.Source("GUI", "GUI")), "",
        (40 downTo 1).map { ComponentLog.Entry(0, "Factory", "entry-$it", it.toLong(), "factory.event") },
        mapOf("Factory" to "Factory"), online, loading, true)

    @Test fun recompositionNeverLoadsOrExportsAndOfflineActionsAreDisabled() {
        var state by mutableStateOf(state())
        val selected = ArrayList<String>()
        var reads = 0
        var exports = 0
        compose.setContent {
            YoloTheme { ComponentLogScreen(state, selected::add, { reads++ }, { exports++ }) }
        }
        compose.onNodeWithText("entry-40", substring = true).assertExists()
        compose.runOnIdle { state = state.copy(online = false) }
        compose.onNodeWithText("Ältere Einträge laden").assertIsNotEnabled()
        compose.runOnIdle {
            assertEquals(0, reads)
            assertEquals(0, exports)
            assertTrue(selected.isEmpty())
            state = state.copy(online = true)
        }
        compose.onNodeWithText("Ältere Einträge laden").performClick()
        compose.runOnIdle { assertEquals(1, reads) }
    }

    @Test fun sourceSelectionIsExplicitAndNewestInsertionsPreserveTheScrolledRowAndOffset() {
        var state by mutableStateOf(state())
        val selected = ArrayList<String>()
        compose.setContent {
            YoloTheme {
                Box(Modifier.height(400.dp)) { ComponentLogScreen(state, selected::add, {}, {}) }
            }
        }
        compose.onNodeWithTag("component-log-rows").performScrollToIndex(10)
        val before = compose.onNodeWithText("entry-30", substring = true).fetchSemanticsNode().positionInRoot.y
        compose.runOnIdle {
            state = state.copy(rows = listOf(ComponentLog.Entry(0, "Factory", "new", 41, "factory.event")) + state.rows)
        }
        val after = compose.onNodeWithText("entry-30", substring = true).fetchSemanticsNode().positionInRoot.y
        assertEquals(before, after, 1f)
        compose.onNodeWithText("Alle Komponenten").performClick()
        compose.onNodeWithText("GUI").performClick()
        compose.runOnIdle { assertEquals(listOf("GUI"), selected) }
    }

    @Test fun onlyExplicitExportInvokesTheCallback() {
        var exports = 0
        compose.setContent { YoloTheme { ComponentLogScreen(state(), {}, {}, { exports++ }) } }
        val label = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
            .targetContext.getString(R.string.component_log_export)
        compose.runOnIdle { assertEquals(0, exports) }
        compose.onNodeWithText(label).performClick()
        compose.runOnIdle { assertEquals(1, exports) }
    }
}
