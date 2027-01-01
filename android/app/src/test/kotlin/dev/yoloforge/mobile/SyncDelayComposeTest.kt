package dev.yoloforge.mobile

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import org.json.JSONObject
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SyncDelayComposeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun detailedDeviceTileHasNoSecondGenericRunningOrWaitingText() {
        val detail = SyncDelay("personal/r1", "41", "c1", "Runner Linux schreibt den Index", null)
        val tile =
            runnerCheckoutTile(
                SyncTile("Runner Linux", "", SyncStatus.RUNNING, "", "", delays = listOf(detail)),
                JSONObject()
                    .put("phase", "syncing")
                    .put("path", "/runner/project")
                    .put("commit", "local123"),
                true,
                "",
                null,
                "main123",
            )
        compose.setContent {
            YoloTheme { SyncTileScreen(tile, painterResource(R.drawable.ic_clock), false) { it } }
        }
        compose
            .onNodeWithText(
                "personal/r1 · Einreichung 41 · Auftrag c1: Runner Linux schreibt den Index"
            )
            .assertExists()
        compose.onNodeWithText("Sync läuft").assertDoesNotExist()
        compose.onNodeWithText("Warte auf Integration").assertDoesNotExist()
        compose
            .onNodeWithText("Lokaler Commit local123 · Factory-Commit main123")
            .assertDoesNotExist()
    }

    @Test
    fun causalStatusAndRetryRemainVisibleWithLiveCliDisabledAndReplaceOldCause() {
        val details =
            mutableStateOf(
                listOf(SyncDelay("desktop/d1", "41", "c1", "Runner Linux schreibt den Index", 1))
            )
        compose.setContent {
            YoloTheme {
                Column {
                    for (detail in details.value) SyncDelayContent(detail)
                    SyncCliContent(false, {}, SyncCliFeed(), "")
                }
            }
        }
        val first = "desktop/d1 · Einreichung 41 · Auftrag c1: Runner Linux schreibt den Index"
        compose.onNodeWithText(first).assertExists()
        compose
            .onNodeWithText("Warte auf den geplanten automatischen Wiederholungsversuch.")
            .assertExists()
        compose.onNodeWithText("Protokoll aufklappen").assertDoesNotExist()
        compose.runOnIdle {
            details.value =
                listOf(
                    SyncDelay("desktop/d1", "42", null, "git fetch: Verbindung zurückgesetzt", null)
                )
        }
        compose.onNodeWithText(first).assertDoesNotExist()
        compose
            .onNodeWithText("desktop/d1 · Einreichung 42: git fetch: Verbindung zurückgesetzt")
            .assertExists()
        compose
            .onNodeWithText("Warte auf den geplanten automatischen Wiederholungsversuch.")
            .assertDoesNotExist()
        compose.runOnIdle { details.value = emptyList() }
        compose
            .onNodeWithText("desktop/d1 · Einreichung 42: git fetch: Verbindung zurückgesetzt")
            .assertDoesNotExist()
    }
}
