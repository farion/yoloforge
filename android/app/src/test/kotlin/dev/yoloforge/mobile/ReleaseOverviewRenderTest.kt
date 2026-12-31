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

    @Test
    fun identicalRefreshKeepsMountedCardsAndRealChangesAreRendered() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val data =
            JSONObject("""{"runners":[],"history":[{"id":"run","status":"running","tag":"v1"}]}""")
        lateinit var list: LinearLayout
        compose.setContent {
            AndroidView(
                factory = {
                    activity.online = true
                    activity.projectId = "project"
                    LinearLayout(activity).also {
                        list = it
                        it.orientation = LinearLayout.VERTICAL
                        activity.releaseList = it
                        activity.renderReleases(data, false)
                    }
                }
            )
        }
        compose.onNodeWithContentDescription("v1").assertIsDisplayed()
        compose.runOnUiThread {
            val cards = (0 until list.childCount).map(list::getChildAt)
            repeat(3) { activity.renderReleases(JSONObject(data.toString()), false) }
            assertEquals(cards, (0 until list.childCount).map(list::getChildAt))
            val updated = JSONObject(data.toString())
            updated.getJSONArray("history").getJSONObject(0).put("tag", "v2")
            activity.renderReleases(updated, false)
        }
        compose.onNodeWithContentDescription("v2").assertIsDisplayed()
        compose.onNodeWithContentDescription("v1").assertDoesNotExist()
        compose.runOnUiThread { activity.renderReleases(data, true) }
        compose
            .onNodeWithText("Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut.")
            .assertIsDisplayed()
        compose.runOnUiThread { activity.renderReleases(data, false) }
        compose
            .onNodeWithText("Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut.")
            .assertDoesNotExist()
    }

    @Test
    fun sectionRefreshRetainsThePageAndHistoryCursorEvenWhenTheReadFails() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        activity.projectId = "project"
        activity.releaseListProject = "project"
        activity.releaseHistoryBefore = "older-page"
        val list = LinearLayout(activity)
        activity.releaseList = list
        val generation = activity.generation
        // No credentials: exercise read failure without opening a network connection.
        activity.releases()
        assertSame(list, activity.releaseList)
        assertEquals(generation, activity.generation)
        assertEquals("older-page", activity.releaseHistoryBefore)
        assertNull(activity.loading)
        assertTrue(activity.releaseOverviewFailed)
    }

    @Test
    fun runningReleaseDoesNotPublishAnUnsolicitedReservationBannerButReadErrorsRemainVisible() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val data =
            JSONObject(
                """{"busy":true,"runners":[{"configuration":{"state":"ready",
            "definition":{"script":"release"}}}],"history":[{"id":"run","status":"running","tag":"v1"}]}"""
            )
        compose.setContent {
            AndroidView(
                factory = {
                    activity.online = true
                    activity.projectId = "project"
                    LinearLayout(activity).also {
                        it.orientation = LinearLayout.VERTICAL
                        activity.releaseList = it
                        activity.renderReleases(data, false)
                    }
                }
            )
        }
        compose.onNodeWithText("Release-Verlauf").assertIsDisplayed()
        compose.onNodeWithContentDescription("v1").assertIsDisplayed()
        compose.onNodeWithText(ProjectRelease.busyReason(data)).assertDoesNotExist()
        assertTrue(ProjectRelease.busyReason(data).contains("reserviert"))
        compose.runOnUiThread { activity.renderReleases(data, true) }
        compose
            .onNodeWithText("Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut.")
            .assertIsDisplayed()
    }
}
