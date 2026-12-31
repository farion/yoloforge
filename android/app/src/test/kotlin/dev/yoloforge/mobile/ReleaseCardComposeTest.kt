package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ReleaseCardComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun completedAndFailedReleasesUseTwoCompactLinesAtNarrowAndWideWidths() {
        val failed = mutableStateOf(false)
        val width = mutableStateOf(240.dp)
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value)) {
                    ReleaseCard(
                        "v1.2.3",
                        if (failed.value) "Fehlgeschlagen" else "Erfolgreich",
                        if (failed.value) FactoryStyle.RED else FactoryStyle.GREEN,
                        "27.12.2026 · 2 min",
                        canFix = failed.value,
                        fixBlocked = null,
                        open = {},
                        fix = {},
                    )
                }
            }
        }
        for (cardWidth in listOf(240.dp, 360.dp)) for (isFailed in listOf(false, true)) {
            compose.runOnIdle {
                width.value = cardWidth
                failed.value = isFailed
            }
            val tile = compose.onNodeWithContentDescription("v1.2.3").getUnclippedBoundsInRoot()
            val title =
                compose.onNodeWithText("v1.2.3", useUnmergedTree = true).getUnclippedBoundsInRoot()
            val status =
                compose
                    .onNode(
                        SemanticsMatcher.expectValue(
                            SemanticsProperties.StateDescription,
                            if (isFailed) "Fehlgeschlagen" else "Erfolgreich",
                        ),
                        useUnmergedTree = true,
                    )
                    .getUnclippedBoundsInRoot()
            val metadata =
                compose
                    .onNodeWithText("27.12.2026 · 2 min", useUnmergedTree = true)
                    .getUnclippedBoundsInRoot()
            assertTrue("No spare row above title", title.top - tile.top <= 14.dp)
            assertTrue(
                "Title and status share a row",
                title.top < status.bottom && status.top < title.bottom,
            )
            assertTrue("Title retains space", title.right - title.left > 0.dp)
            assertTrue("No spare row below metadata", tile.bottom - metadata.bottom <= 14.dp)
            assertTrue("Compact tile height: $tile", tile.bottom - tile.top <= 72.dp)
            if (isFailed) {
                val action =
                    compose
                        .onNodeWithContentDescription("Release im Chat reparieren")
                        .getUnclippedBoundsInRoot()
                assertEquals(48.dp, action.right - action.left)
                assertEquals(48.dp, action.bottom - action.top)
                assertTrue(action.right <= tile.right)
            }
        }
    }

    @Test
    fun offlineRepairIsDisabledButReleaseLogStillOpens() {
        var opens = 0
        compose.setContent {
            YoloTheme {
                ReleaseCard(
                    "v1.2.3",
                    "Fehlgeschlagen",
                    FactoryStyle.RED,
                    "",
                    canFix = true,
                    fixBlocked = "Keine Verbindung zur Factory.",
                    open = { opens++ },
                    fix = { fail("Offline repair") },
                )
            }
        }
        compose.onNodeWithContentDescription("Release im Chat reparieren").assertIsNotEnabled()
        compose.onNodeWithText("v1.2.3", useUnmergedTree = true).performTouchInput { click() }
        compose.runOnIdle { assertEquals(1, opens) }
    }

    @Test
    fun statusLeadsAndRepairTrailsTheTitleLikeDesktop() {
        val canFix = mutableStateOf(false)
        val width = mutableStateOf(240.dp)
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value)) {
                    ReleaseCard(
                        "v1.2.3",
                        "Fehlgeschlagen",
                        FactoryStyle.RED,
                        "27.12.2026 · 2 min",
                        canFix = canFix.value,
                        fixBlocked = null,
                        open = {},
                        fix = {},
                    )
                }
            }
        }
        for (cardWidth in listOf(240.dp, 360.dp)) {
            compose.runOnIdle {
                width.value = cardWidth
                canFix.value = false
            }
            val statusNode =
                compose.onNode(
                    SemanticsMatcher.expectValue(
                        SemanticsProperties.StateDescription,
                        "Fehlgeschlagen",
                    ),
                    useUnmergedTree = true,
                )
            val withoutAction = statusNode.getUnclippedBoundsInRoot()
            compose.runOnIdle { canFix.value = true }
            val withAction = statusNode.getUnclippedBoundsInRoot()
            val tile = compose.onNodeWithContentDescription("v1.2.3").getUnclippedBoundsInRoot()
            val action =
                compose
                    .onNodeWithContentDescription("Release im Chat reparieren")
                    .getUnclippedBoundsInRoot()
            val title =
                compose.onNodeWithText("v1.2.3", useUnmergedTree = true).getUnclippedBoundsInRoot()
            assertEquals(withoutAction.left, withAction.left)
            assertEquals(tile.left + 12.dp, withAction.left)
            assertTrue(withAction.right <= title.left && title.right <= action.left)
            assertEquals(tile.right - 12.dp, action.right)
        }
    }

    @Test
    fun repairDoesNotAlsoOpenTheReleaseLog() {
        var opens = 0
        var fixes = 0
        compose.setContent {
            YoloTheme {
                ReleaseCard(
                    "v1.2.3",
                    "Fehlgeschlagen",
                    FactoryStyle.RED,
                    "27.12.2026 · 2 min",
                    canFix = true,
                    fixBlocked = null,
                    open = { opens++ },
                    fix = { fixes++ },
                )
            }
        }
        compose.onNodeWithContentDescription("Release im Chat reparieren").performClick()
        compose.runOnIdle {
            assertEquals(1, fixes)
            assertEquals(0, opens)
        }
    }
}
