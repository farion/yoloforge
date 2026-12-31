package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class InfrastructureComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun openDeliveryDetailsRefreshAndDisappearWithTheIssue() {
        fun work(message: String) =
            RunnerWork.project(listOf(RunnerIssue("Result delivery 1", message, true)), emptyList())
        var state by mutableStateOf(work("offline"))
        compose.setContent { YoloTheme { RunnerWorkScreen(state.entries) } }
        compose.onNodeWithText("Result delivery 1: offline").assertDoesNotExist()
        compose.onNodeWithText("Technische Details").performClick()
        compose.onNodeWithText("Result delivery 1: offline").assertExists()
        compose.runOnIdle { state = work("timeout") }
        compose.onNodeWithText("Result delivery 1: timeout").assertExists()
        compose.onNodeWithText("Result delivery 1: offline").assertDoesNotExist()
        compose.runOnIdle { state = RunnerWork.project(emptyList(), emptyList()) }
        compose.onNodeWithText("Technische Details").assertDoesNotExist()
        compose.onNodeWithText("Keine laufenden Tätigkeiten.").assertExists()
    }

    private fun nodes() =
        listOf(
            node(Infrastructure.Kind.SERVER, "Factory-Server", FactoryStyle.BLUE),
            node(Infrastructure.Kind.CLIENT, "Desktop", FactoryStyle.GREEN),
            node(Infrastructure.Kind.RUNNER, "Test Runner", FactoryStyle.RED),
        )

    private fun node(kind: Infrastructure.Kind, title: String, color: Int) =
        Infrastructure.Node(
            kind,
            title,
            R.drawable.ic_cpu,
            "Online",
            color,
            color,
            listOf("2001:db8::5", "OpenCode: bereit · 1.0.0", "1 aktiv · 1 warten · 1 eingereiht"),
            100000L,
            false,
        )

    @Test
    fun cardsAndOverpassesKeepTheActualTopologyGeometryAfterResize() {
        var width by mutableStateOf(280)
        val clicked = ArrayList<Int>()
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(1f, 1f)) {
                YoloTheme {
                    Box(Modifier.requiredWidth(width.dp).background(Color(FactoryStyle.PANEL))) {
                        InfrastructureScreen(nodes(), { painterResource(it.icon) }, clicked::add)
                    }
                }
            }
        }
        for (next in listOf(280, 320)) {
            compose.runOnIdle { width = next }
            val topology = compose.onNodeWithTag("infrastructure-topology")
            val root = topology.fetchSemanticsNode().boundsInRoot
            val cards =
                (0..2).map {
                    compose
                        .onNodeWithTag("infrastructure-card-$it")
                        .fetchSemanticsNode()
                        .boundsInRoot
                }
            for (card in cards) {
                assertEquals(root.left, card.left, 1f)
                assertEquals((root.width.toInt() * 2 / 3).toFloat(), card.width, 1f)
            }
            assertEquals(
                3,
                compose
                    .onAllNodesWithText("OpenCode: bereit · 1.0.0", useUnmergedTree = true)
                    .fetchSemanticsNodes()
                    .size,
            )
            val image = topology.captureToImage().toPixelMap()
            val firstRail = cards[0].right - root.left + (root.right - cards[0].right) / 3f
            val secondPort = cards[0].top - root.top + cards[0].height * 2f / 3f
            val runnerPort = (cards[2].top + cards[2].bottom) / 2f - root.top
            fun assertColorNear(color: Int, x: Float, y: Float) {
                val found =
                    (-1..1).any { dx ->
                        (-1..1).any { dy ->
                            val px = (x.toInt() + dx).coerceIn(0, image.width - 1)
                            val py = (y.toInt() + dy).coerceIn(0, image.height - 1)
                            image[px, py].toArgb() == color
                        }
                    }
                assertTrue("Missing topology color at $x/$y", found)
            }
            assertColorNear(FactoryStyle.GREEN, firstRail, secondPort)
            assertColorNear(FactoryStyle.RED, firstRail, secondPort - 4f)
            assertColorNear(FactoryStyle.RED, cards[0].right - root.left + 8f, runnerPort)
        }
        compose.runOnIdle { assertTrue(clicked.isEmpty()) }
        compose.onNodeWithContentDescription("Test Runner").performClick()
        compose.runOnIdle { assertEquals(listOf(2), clicked) }
    }

    @Test
    fun heartbeatOnlyUpdatesKeepTheLatestNodeAndCallbackWithoutReadingAnything() {
        lateinit var host: InfrastructureView
        val initial = nodes()
        val clicked = ArrayList<Long>()
        compose.setContent {
            AndroidView(
                factory = { context ->
                    InfrastructureView(context).also {
                        host = it
                        it.show(initial) { node -> clicked.add(-node.observed) }
                    }
                }
            )
        }
        compose.runOnIdle {
            host.show(initial.map { it.copy(observed = 200000) }) { clicked.add(it.observed) }
            assertTrue(clicked.isEmpty())
        }
        compose.onNodeWithContentDescription("Test Runner").performClick()
        compose.runOnIdle { assertEquals(listOf(200000L), clicked) }
    }
}
