package dev.yoloforge.mobile

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w500dp-h900dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SyncCliComposeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun togglePreviewExpansionAndDeviceFilterOperateOnExistingOutput() {
        val enabled = mutableStateOf(false)
        var copied = ""
        val feed =
            SyncCliFeed()
                .append(
                    SyncCliBatch(
                        42u,
                        listOf(
                            SyncCliLine("Desktop", "fetch", 1),
                            SyncCliLine("Runner Linux", "merge", 2),
                            SyncCliLine("Desktop", " ", 3),
                            SyncCliLine("Runner Linux", "done", 4),
                            SyncCliLine("Desktop", "push", 5),
                        ),
                        true,
                    )
                )
        compose.setContent {
            YoloTheme {
                Column {
                    Row(Modifier.fillMaxWidth()) {
                        Spacer(Modifier.weight(1f))
                        NavigationActionScreen(
                            "Live-CLI",
                            painterResource(R.drawable.ic_terminal_window),
                            null,
                            enabled.value,
                        ) {
                            enabled.value = !enabled.value
                        }
                    }
                    SyncCliContent(enabled.value, feed, "", { copied = it })
                }
            }
        }
        compose.onNodeWithText("Desktop · push").assertDoesNotExist()
        val toggle = compose.onNodeWithContentDescription("Live-CLI")
        toggle.assertIsOff().performClick().assertIsOn()
        val toggleBounds = toggle.getUnclippedBoundsInRoot()
        val previewBounds = compose.onNodeWithText("Desktop · push").getUnclippedBoundsInRoot()
        assertTrue(toggleBounds.bottom <= previewBounds.top)
        assertTrue(toggleBounds.left > previewBounds.left)
        compose.onNodeWithText("Desktop · fetch").assertDoesNotExist()
        compose.onNodeWithText("Runner Linux · merge").assertExists()
        compose.onNodeWithText("Runner Linux · done").assertExists()
        compose.onNodeWithText("Desktop · push").assertExists()
        compose
            .onNodeWithText("Protokollgrenze erreicht: Ältere Ausgabe ist nicht mehr verfügbar.")
            .assertExists()
        compose.onNodeWithText("Protokoll aufklappen").performClick()
        compose.onNodeWithText("[1970-01-01T00:00:00.001Z] Desktop · fetch").assertExists()
        compose.onNodeWithText("[1970-01-01T00:00:00.002Z] Runner Linux · merge").assertExists()
        compose.onNodeWithText("Desktop", substring = false).performClick()
        compose.onNodeWithText("[1970-01-01T00:00:00.001Z] Desktop · fetch").assertExists()
        compose
            .onNodeWithText("[1970-01-01T00:00:00.002Z] Runner Linux · merge")
            .assertDoesNotExist()
        compose.onNodeWithText("Ausgabe kopieren").performClick()
        compose.runOnIdle {
            assertEquals(
                "[1970-01-01T00:00:00.001Z] Desktop · fetch\n[1970-01-01T00:00:00.003Z] Desktop ·  \n[1970-01-01T00:00:00.005Z] Desktop · push",
                copied,
            )
        }
        compose.onNodeWithText("Protokoll einklappen").performClick()
        compose.onNodeWithText("Runner Linux · merge").assertExists()
        toggle.performClick().assertIsOff()
        compose.onNodeWithText("Protokoll aufklappen").assertDoesNotExist()
    }

    @Test
    fun scrollingHistoryPausesFollowingUntilUserResumes() {
        val feed =
            mutableStateOf(
                SyncCliFeed()
                    .append(
                        SyncCliBatch(
                            100u,
                            (1..100).map { SyncCliLine("Runner", "Ausgabe $it", it.toLong()) },
                            false,
                        )
                    )
            )
        compose.setContent { YoloTheme { SyncCliContent(true, feed.value, "") } }
        compose.onNodeWithText("Protokoll aufklappen").performClick()
        val output = compose.onNodeWithTag("sync-cli-output")
        compose.waitForIdle()
        val atEnd = output.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
        assertEquals(0f, atEnd.value(), 0.01f)
        output.performTouchInput { swipeDown() }
        compose.waitForIdle()
        compose.onNodeWithText("Ausgabe mitlaufen lassen").assertExists()
        val anchor =
            compose
                .onAllNodesWithText("Ausgabe ", substring = true)
                .fetchSemanticsNodes()
                .first()
                .config[SemanticsProperties.Text]
                .first()
                .text
        val before = compose.onNodeWithText(anchor).getUnclippedBoundsInRoot()
        compose.runOnIdle {
            feed.value =
                feed.value.append(
                    SyncCliBatch(101u, listOf(SyncCliLine("Runner", "Neue Ausgabe", 101)), false)
                )
        }
        compose.waitForIdle()
        val paused = output.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
        assertEquals(before, compose.onNodeWithText(anchor).getUnclippedBoundsInRoot())
        assertTrue(paused.value() > 0)
        compose.onNodeWithText("Ausgabe mitlaufen lassen").performClick()
        compose.waitForIdle()
        val resumed =
            output.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
        assertEquals(0f, resumed.value(), 0.01f)
    }

    @Test
    fun largeOutputOnlyComposesVisibleRowsButCopiesTheEntireFilteredBuffer() {
        val rows =
            (1..4000).map { SyncCliLine("Runner", "Ausgabe $it " + "x".repeat(80), it.toLong()) }
        val feed = SyncCliFeed().append(SyncCliBatch(4000u, rows, false))
        var copied = ""
        compose.setContent { YoloTheme { SyncCliContent(true, feed, "", { copied = it }) } }
        compose.onNodeWithText("Protokoll aufklappen").performClick()
        compose.onNodeWithText("Ausgabe 4000 ", substring = true).assertExists()
        compose.onNodeWithText("Ausgabe 1 ", substring = true).assertDoesNotExist()
        assertTrue(
            compose
                .onAllNodesWithText("Runner · Ausgabe ", substring = true)
                .fetchSemanticsNodes()
                .size < 30
        )
        compose.onNodeWithText("Ausgabe kopieren").performClick()
        compose.runOnIdle {
            assertEquals(4000, copied.lines().size)
            assertTrue(copied.startsWith("[1970-01-01T00:00:00.001Z] Runner · Ausgabe 1 "))
            assertTrue(copied.contains("[1970-01-01T00:00:04Z] Runner · Ausgabe 4000 "))
        }
    }
}
