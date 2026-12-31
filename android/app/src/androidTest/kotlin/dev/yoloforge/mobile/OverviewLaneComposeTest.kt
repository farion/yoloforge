package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class OverviewLaneComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun twentyCardLimitAndExpansionArePreservedWithoutNativeContentWidgets() {
        lateinit var lane: OverviewLane
        var expanded = false
        var count = 20
        fun render() {
            lane.setCount(count, 3)
            lane.setCards(
                count,
                expanded,
                { index ->
                    lane.cards.addView(
                        CollectionContent(lane.context).apply {
                            show(listOf("$index")) { Text("$index") }
                        }
                    )
                },
                {
                    expanded = !expanded
                    render()
                },
            )
        }
        compose.setContent {
            AndroidView(
                factory = { context ->
                    OverviewLane(context, "Implementer", R.drawable.ic_gear_six, true, true).also {
                        lane = it
                        render()
                    }
                }
            )
        }
        val resources = InstrumentationRegistry.getInstrumentation().targetContext.resources
        val initialCaption =
            resources.getQuantityString(
                R.plurals.overview_lane_count_limit,
                20,
                "Implementer",
                20,
                3,
            )
        compose
            .onNode(
                SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading) and
                    hasAnyDescendant(hasText(initialCaption))
            )
            .assertExists()
        compose.runOnIdle {
            assertEquals(20, lane.cards.childCount)
            count = 21
            render()
            assertEquals(21, lane.cards.childCount)
        }
        compose
            .onNodeWithText(resources.getQuantityString(R.plurals.overview_more_intents, 1, 1))
            .performClick()
        compose.runOnIdle {
            assertTrue(expanded)
            assertEquals(22, lane.cards.childCount)
        }
        compose.onNodeWithText("20").assertExists()
        compose.onNodeWithText(resources.getString(R.string.overview_show_less)).performClick()
        compose.runOnIdle {
            assertFalse(expanded)
            assertEquals(21, lane.cards.childCount)
        }
    }
}
