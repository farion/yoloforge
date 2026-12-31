package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class NavigationLayoutComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun selectedRowsKeepCountersAndIndependentAddActionsInsideTheDrawer() {
        var chats = 0
        var intents = 0
        var opened = 0
        var density = 1f
        compose.setContent {
            density = LocalDensity.current.density
            YoloTheme {
                Column(Modifier.width(288.dp)) {
                    for ((title, label) in listOf("Chats" to "+ Chat", "Intents" to "+ Intent")) {
                        Box(Modifier.testTag(title)) {
                            NavigationRowScreen(
                                NavigationItem(
                                    title,
                                    R.drawable.ic_terminal_window,
                                    selected = true,
                                    count = 123,
                                    indicator = R.drawable.ic_warning_circle,
                                    hint = "Antwort erforderlich",
                                    addLabel = label,
                                ),
                                { opened++ },
                                { if (title == "Chats") chats++ else intents++ },
                            )
                        }
                    }
                }
            }
        }
        for ((title, label) in listOf("Chats" to "+ Chat", "Intents" to "+ Intent")) {
            val row = compose.onNodeWithTag(title).fetchSemanticsNode().boundsInRoot
            val action =
                compose.onNodeWithText(label).assertIsDisplayed().fetchSemanticsNode().boundsInRoot
            assertTrue(action.right < row.right)
            assertTrue(action.left > row.left + 150 * density)
            compose.onNodeWithText(label).performClick()
        }
        val counters = compose.onAllNodesWithText("123", useUnmergedTree = true)
        val firstCounter = counters[0].fetchSemanticsNode().boundsInRoot
        val add = compose.onNodeWithText("+ Chat").fetchSemanticsNode().boundsInRoot
        assertTrue(firstCounter.right + 14 * density <= add.left)
        // Check the actual counter paint, not merely the palette helper.
        val pixels = counters[0].captureToImage().toPixelMap()
        assertTrue(
            (0 until pixels.width).any { x ->
                (0 until pixels.height).any { y -> pixels[x, y].toArgb() == NAVIGATION_COUNT_FILL }
            }
        )
        compose.runOnIdle {
            assertEquals(1, chats)
            assertEquals(1, intents)
            assertEquals(0, opened)
        }
    }

    @Test
    fun versionFooterOpensAboutAndAboutCanBeClosed() {
        var about by mutableStateOf(false)
        var closed = false
        compose.setContent {
            YoloTheme {
                AppVersionFooter("1.2.3") { about = true }
                if (about)
                    AppAboutScreen("1.2.3", 400f) {
                        closed = true
                        about = false
                    }
            }
        }
        compose.onNodeWithText("YoloForge App 1.2.3").assertIsDisplayed().performClick()
        compose.runOnIdle {
            assertTrue(about)
            assertFalse(closed)
        }
        compose.onNodeWithText("v1.2.3").assertIsDisplayed()
        compose.onNodeWithText("License GPL v3.0").assertIsDisplayed()
        compose.onNodeWithContentDescription("About schließen").performClick()
        compose.runOnIdle {
            assertTrue(closed)
            assertFalse(about)
        }
    }

    @Test
    fun countersKeepDarkDesktopSurfaceWhiteDigitsAndCompactHorizontalShape() {
        var density = 1f
        compose.setContent {
            density = LocalDensity.current.density
            YoloTheme {
                Column(Modifier.width(288.dp)) {
                    for ((index, count) in listOf(1, 2, 123).withIndex()) {
                        NavigationRowScreen(
                            NavigationItem(
                                "Count",
                                R.drawable.ic_terminal_window,
                                count = count,
                                selected = index == 1,
                            ),
                            {},
                        )
                    }
                }
            }
        }
        val counters = compose.onAllNodesWithTag("navigation-count", useUnmergedTree = true)
        for (index in 0..2) {
            val bounds = counters[index].fetchSemanticsNode().boundsInRoot
            assertEquals(22 * density, bounds.height, 1f)
            assertTrue(bounds.width >= 24 * density - 1f)
            assertTrue(bounds.width > bounds.height)
            val pixels = counters[index].captureToImage().toPixelMap()
            val colors =
                (0 until pixels.width).flatMap { x ->
                    (0 until pixels.height).map { y -> pixels[x, y].toArgb() }
                }
            assertTrue(colors.contains(0xff2a2f38.toInt()))
            assertTrue(colors.contains(android.graphics.Color.WHITE))
            assertFalse(colors.contains(FactoryStyle.pillFill(FactoryStyle.MUTED)))
        }
    }

    @Test
    fun selectedRowsWithoutAddActionStillInsetCountersAndStatus() {
        var density = 1f
        compose.setContent {
            density = LocalDensity.current.density
            YoloTheme {
                Box(Modifier.width(288.dp).testTag("selected-row")) {
                    NavigationRowScreen(
                        NavigationItem(
                            "Releases",
                            R.drawable.ic_package,
                            selected = true,
                            count = 42,
                            indicator = R.drawable.ic_warning_circle,
                            hint = "Release fehlgeschlagen",
                        ),
                        {},
                    )
                }
            }
        }
        val row = compose.onNodeWithTag("selected-row").fetchSemanticsNode().boundsInRoot
        val count =
            compose.onNodeWithText("42", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val status =
            compose
                .onNodeWithContentDescription("Release fehlgeschlagen", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        assertTrue(count.right <= row.right - 14 * density + .5f)
        assertTrue(status.right < count.left)
    }

    @Test
    fun connectionHeaderKeepsNamesNeutralAndColumnsCompact() {
        var density = 1f
        compose.setContent {
            density = LocalDensity.current.density
            YoloTheme {
                Box(Modifier.width(320.dp)) {
                    ConnectionHeaderScreen(
                        listOf(
                            ConnectionItem(
                                "factory",
                                "Factory",
                                "1.0",
                                R.drawable.ic_factory,
                                FactoryStyle.RED,
                                null,
                                InfoTooltip("Factory", "Factory offline"),
                            ),
                            ConnectionItem(
                                "runner",
                                "Runner",
                                "1.0",
                                R.drawable.ic_desktop,
                                FactoryStyle.GREEN,
                                null,
                                InfoTooltip("Runner", "Runner bereit"),
                            ),
                        ),
                        {},
                    )
                }
            }
        }
        val factory = compose.onNodeWithText("Factory", useUnmergedTree = true)
        val runner = compose.onNodeWithText("Runner", useUnmergedTree = true)
        val distance =
            runner.fetchSemanticsNode().boundsInRoot.center.x -
                factory.fetchSemanticsNode().boundsInRoot.center.x
        assertEquals(64 * density, distance, 1f)
        assertTrue(factory.fetchSemanticsNode().boundsInRoot.height <= 14 * density)
        val version =
            compose
                .onAllNodesWithText("1.0", useUnmergedTree = true)[0]
                .fetchSemanticsNode()
                .boundsInRoot
        assertTrue(version.top - factory.fetchSemanticsNode().boundsInRoot.bottom <= 2 * density)
        for ((text, forbidden) in
            listOf(factory to FactoryStyle.RED, runner to FactoryStyle.GREEN)) {
            val pixels = text.captureToImage().toPixelMap()
            assertFalse(
                (0 until pixels.width).any { x ->
                    (0 until pixels.height).any { y -> pixels[x, y].toArgb() == forbidden }
                }
            )
        }
    }
}
