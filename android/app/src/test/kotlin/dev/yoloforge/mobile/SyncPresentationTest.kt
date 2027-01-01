package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SyncPresentationTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun localAndRunnerCommitMessagesRenderInTheStatusColor() {
        val copy =
            SyncTile(
                "Desktop",
                "/copy",
                SyncStatus.CURRENT,
                "main",
                "",
                runnerStatus = "Commit main lokal und bei der Factory",
            )
        val runner =
            runnerCheckoutTile(
                SyncTile("Runner", "/runner", SyncStatus.CURRENT, "main", ""),
                JSONObject().put("phase", "current").put("commit", "main").put("seen_ms", 1),
                true,
                "",
                null,
                "main",
            )
        compose.setContent {
            YoloTheme {
                Column {
                    SyncTileScreen(copy.copy(runnerStatus = "Desktop: ${copy.runnerStatus}"))
                    SyncTileScreen(runner.copy(runnerStatus = "Runner: ${runner.runnerStatus}"))
                }
            }
        }
        for (text in listOf("Desktop: ${copy.runnerStatus}", "Runner: ${runner.runnerStatus}")) {
            val layouts = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText(text).performSemanticsAction(
                SemanticsActions.GetTextLayoutResult
            ) {
                it(layouts)
            }
            assertEquals(Color(FactoryColors.GREEN), layouts.single().layoutInput.style.color)
        }
    }

    @Test
    fun headerToggleRestoresTheExistingPreferenceAfterRecreation() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val header = LinearLayout(activity)
        val toggle = activity.syncCliHeader(header)
        assertEquals(false, toggle.checked)
        assertEquals(header, toggle.parent)
        assertEquals("Live-CLI", toggle.label)
        assertEquals(R.drawable.ic_terminal_window, toggle.icon)
        toggle.action()
        assertEquals(true, toggle.checked)
        val recreated = activity.syncCliHeader(LinearLayout(activity))
        assertEquals(true, recreated.checked)
        recreated.action()
        assertEquals(false, activity.syncCliHeader(LinearLayout(activity)).checked)
    }
}
