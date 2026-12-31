package dev.yoloforge.mobile

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.json.JSONArray
import org.json.JSONObject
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
class RunOutputDialogComposeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun releaseKeepsMetadataOrderCancelActionAndCachedOutputOffline() {
        var online = true
        val cancellations = mutableListOf<String>()
        val raw = " first\r\n\t[raw] <log> "
        val data =
            JSONObject()
                .put(
                    "release",
                    JSONObject()
                        .put("status", "running")
                        .put("started_unix_ms", 123)
                        .put("runner", "r1")
                        .put("script", "v7")
                        .put("checkout_commit", "abc"),
                )
                .put("log", raw)
        lateinit var dialog: ReleaseOutputDialog
        compose.runOnIdle {
            dialog =
                ReleaseOutputDialog(
                    compose.activity,
                    "project",
                    "release",
                    null,
                    mutableMapOf(),
                    { error("No request expected") },
                    { online },
                    object : ReleaseOutputDialog.Host {
                        override fun runnerName(id: String) = "Runner $id"

                        override fun date(unixMs: Long) = "Date $unixMs"

                        override fun cancel(path: String) {
                            cancellations.add(path)
                        }
                    },
                )
            dialog.show()
            dialog.render(data)
        }
        try {
            val ordered =
                listOf("Date 123", "Runner: Runner r1", "Skriptversion: v7", "Ausgangscommit: abc")
            ordered.zipWithNext().forEach { (first, next) ->
                assertTrue(bounds(first).top < bounds(next).top)
            }
            assertTrue(bounds("Skriptversion: v7").left > bounds("Date 123").left)
            assertTrue(bounds("Release-Log").top < bounds(raw).top)
            compose.onNodeWithText("Release abbrechen").performClick()
            compose.runOnIdle {
                assertEquals(listOf("/v1/projects/project/releases/release"), cancellations)
                online = false
                dialog.render(data)
            }
            compose.onNodeWithText("Release abbrechen").assertDoesNotExist()
            assertTrue(bounds("Keine Verbindung zur Factory.").top < bounds(raw).top)
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun validationKeepsItsOutputWhenStatusChangesWithoutNewLog() {
        val raw = " first\r\n\t[raw] <log> "
        val initial =
            JSONObject()
                .put("id", "run")
                .put("integration", 42)
                .put("commit", "abc")
                .put("runner", "r1")
                .put("state", "running")
                .put("log", raw)
        val expected =
            "$ bash .factory/validate.sh\nCommit: abc\nRunner: r1\nLaufend oder wartend · Exit: —\n\n\n$raw"
        lateinit var dialog: ValidationOutputDialog
        compose.runOnIdle {
            dialog =
                ValidationOutputDialog(compose.activity, initial, { false }) { _, _ ->
                    error("No request expected")
                }
            dialog.show()
        }
        try {
            val runningOutput = bounds(expected)
            assertTrue(bounds("In Ausführung").top < runningOutput.top)
            compose.runOnIdle {
                val summary =
                    JSONObject(initial.toString()).put("state", "succeeded").apply { remove("log") }
                dialog.refresh(JSONObject().put("validations", JSONArray().put(summary)))
            }
            compose.onNodeWithText("In Ausführung").assertDoesNotExist()
            val completedOutput = bounds(expected)
            assertTrue(bounds("Erfolgreich").top < completedOutput.top)
            assertTrue(completedOutput.left < runningOutput.left)
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    private fun bounds(text: String) = compose.onNodeWithText(text).getUnclippedBoundsInRoot()
}
