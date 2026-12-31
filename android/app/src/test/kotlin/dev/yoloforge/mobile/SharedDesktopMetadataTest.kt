package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SharedDesktopMetadataTest {
    private fun response(
        boot: String = "boot",
        cursor: Long = 1,
        unchanged: Boolean = false,
    ): JSONObject =
        JSONObject()
            .put(
                "snapshot",
                JSONObject()
                    .put("boot_id", boot)
                    .put("event_cursor", cursor)
                    .put("projects", JSONArray())
                    .put("runner_names", JSONObject())
                    .put(
                        "server_capabilities",
                        JSONArray().put(SharedDesktopMetadata.CAPABILITY).apply {
                            if (unchanged) put(SharedDesktopMetadata.UNCHANGED)
                        },
                    ),
            )
            .put("project_picker", JSONObject())
            .put("rows", JSONArray())

    @Test
    fun restoresOnlySharedMetadataAndNeverLiveRows() {
        val cache = SharedDesktopMetadata()
        val query = JSONObject().put("project", "p")
        cache.read(query) {
            assertFalse(it.has("shared_since"))
            response().apply {
                getJSONObject("snapshot").getJSONArray("projects").put(JSONObject().put("id", "p"))
                getJSONObject("snapshot").getJSONObject("runner_names").put("r", "Runner")
                getJSONObject("project_picker")
                    .put(
                        "p",
                        JSONObject()
                            .put("has_logo", true)
                            .put("validation_script_observation", "pending"),
                    )
            }
        }
        val next =
            cache.read(query) {
                assertEquals(1L, it.getLong("shared_since"))
                response(cursor = 2, unchanged = true).apply {
                    getJSONObject("project_picker")
                        .put(
                            "p",
                            JSONObject()
                                .put("has_logo", false)
                                .put("validation_script", true)
                                .put("validation_script_observation", "ready"),
                        )
                }
            }
        assertEquals(1, next.getJSONObject("snapshot").getJSONArray("projects").length())
        assertEquals(
            "Runner",
            next.getJSONObject("snapshot").getJSONObject("runner_names").getString("r"),
        )
        assertEquals(0, next.getJSONArray("rows").length())
        assertTrue(next.getJSONObject("project_picker").getJSONObject("p").getBoolean("has_logo"))
        assertEquals(
            "ready",
            next
                .getJSONObject("project_picker")
                .getJSONObject("p")
                .getString("validation_script_observation"),
        )
        cache.read(JSONObject().put("project", "other")) {
            assertFalse(it.has("shared_since"))
            response()
        }
    }

    @Test
    fun restartNeverReusesOldMetadata() {
        val cache = SharedDesktopMetadata()
        val query = JSONObject()
        cache.read(query) { response() }
        try {
            cache.read(query) { response(boot = "new", unchanged = true) }
            fail("A stale metadata boundary must be rejected")
        } catch (_: IOException) {}
        cache.read(query) {
            assertFalse(it.has("shared_since"))
            response(boot = "new")
        }
    }
}
