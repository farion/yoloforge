package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ReleaseOverviewRenderTest {
    @get:Rule val compose = createComposeRule()

    @Test fun runningReleaseDoesNotPublishAnUnsolicitedReservationBannerButReadErrorsRemainVisible() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val data = JSONObject("""{"busy":true,"runners":[{"configuration":{"state":"ready",
            "definition":{"script":"release"}}}],"history":[{"id":"run","status":"running","tag":"v1"}]}""")
        compose.setContent {
            AndroidView(factory = {
                activity.online = true
                activity.projectId = "project"
                LinearLayout(activity).also {
                    it.orientation = LinearLayout.VERTICAL
                    activity.releaseList = it
                    activity.renderReleases(data, false)
                }
            })
        }
        compose.onNodeWithText("Release-Verlauf").assertIsDisplayed()
        compose.onNodeWithContentDescription("v1").assertIsDisplayed()
        compose.onNodeWithText(ProjectRelease.busyReason(data)).assertDoesNotExist()
        assertTrue(ProjectRelease.busyReason(data).contains("reserviert"))
        compose.runOnUiThread { activity.renderReleases(data, true) }
        compose.onNodeWithText("Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut.")
            .assertIsDisplayed()
    }
}
