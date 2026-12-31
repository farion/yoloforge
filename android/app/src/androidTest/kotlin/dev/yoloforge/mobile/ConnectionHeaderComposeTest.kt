package dev.yoloforge.mobile

import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertWidthIsEqualTo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ConnectionHeaderComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun fourColumnsResizeAndAllRunnersRemainReachableWithoutRecreatingTheHost() {
        var width by mutableStateOf(240)
        val items =
            (0 until 6).map {
                ConnectionHeader.Item(
                    "runner:$it",
                    "Runner with a very long name $it",
                    "1.2.3",
                    R.drawable.ic_desktop,
                    FactoryStyle.GREEN,
                    ProjectSync.Status.CURRENT,
                    "Full runner details $it",
                )
            }
        lateinit var header: ConnectionHeaderView
        val opened = ArrayList<String>()
        compose.setContent {
            AndroidView(
                modifier = Modifier.width(width.dp),
                factory = { context ->
                    ConnectionHeaderView(context).also {
                        header = it
                        it.render(items) { key -> opened.add(key) }
                    }
                },
            )
        }
        for (next in listOf(240, 320, 280)) {
            compose.runOnIdle { width = next }
            compose
                .onNodeWithContentDescription("Full runner details 0")
                .assertWidthIsEqualTo((next / 4).dp)
            compose
                .onNodeWithContentDescription("Full runner details 5")
                .performScrollTo()
                .performClick()
        }
        compose.runOnIdle {
            assertEquals(listOf("runner:5", "runner:5", "runner:5"), opened)
            header.render(items) { opened.add("new:$it") }
        }
        compose
            .onNodeWithContentDescription("Full runner details 0")
            .performScrollTo()
            .performClick()
        compose.runOnIdle { assertEquals("new:runner:0", opened.last()) }
    }

    @Test
    fun syncStatusHasExplicitSemanticsAndFactoryContentRemainsVisibleWithoutAProject() {
        var status by mutableStateOf<ProjectSync.Status?>(ProjectSync.Status.CURRENT)
        compose.setContent {
            YoloTheme {
                ConnectionHeaderScreen(
                    listOf(
                        ConnectionHeader.Item(
                            "factory",
                            "Factory",
                            "1.2.3",
                            R.drawable.ic_factory,
                            FactoryStyle.GREEN,
                            status,
                            "Factory details",
                        )
                    )
                ) {}
            }
        }
        for (next in ProjectSync.Status.values()) {
            compose.runOnIdle { status = next }
            compose
                .onNodeWithContentDescription("Factory details")
                .assert(
                    SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, next.label)
                )
        }
        compose.runOnIdle { status = null }
        compose
            .onNodeWithContentDescription("Factory details")
            .assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, ""))
        compose.onNodeWithText("Factory", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("1.2.3", useUnmergedTree = true).assertExists()
    }

    @Test
    fun existingStructuredTooltipStillSeparatesSyncResourcesActivityAndNotes() {
        val info =
            InfoTooltip(
                "Runner",
                "v1.2.3",
                emptyList(),
                InfoTooltip.Component(
                    "Online",
                    FactoryStyle.GREEN,
                    "Sync aktuell",
                    listOf("CPU 12 % · Host 30 %", "RAM 358 MiB"),
                    "Reviewer",
                    "Example notice",
                ),
            )
        var width by mutableStateOf(240)
        compose.setContent {
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.ui.platform.LocalDensity provides
                    androidx.compose.ui.unit.Density(.5f, 1f)
            ) {
                androidx.compose.foundation.layout.Box(Modifier.width(width.dp)) {
                    YoloTheme { InfoTooltipScreen(info) }
                }
            }
        }
        for (next in listOf(240, 360)) {
            compose.runOnIdle { width = next }
            val name = compose.onNodeWithText("Runner").fetchSemanticsNode().boundsInRoot
            val status = compose.onNodeWithText("Online").fetchSemanticsNode().boundsInRoot
            val version = compose.onNodeWithText("v1.2.3").fetchSemanticsNode().boundsInRoot
            assertTrue(status.left >= name.right)
            assertTrue(version.top >= name.bottom)
            for (section in info.componentSections()) {
                val title = compose.onNodeWithText(section.title).fetchSemanticsNode().boundsInRoot
                val body = compose.onNodeWithText(section.body).fetchSemanticsNode().boundsInRoot
                assertTrue(body.top >= title.bottom)
            }
        }
    }
}
