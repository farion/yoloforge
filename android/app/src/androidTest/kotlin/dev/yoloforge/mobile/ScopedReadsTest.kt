package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ScopedReadsTest {
    @Test
    fun nativeViewKeepsArtworkAndModelCachingWithoutMetadataMarkers() {
        DelayedFactory().use { factory ->
            val project = JSONObject().put("id", "project").put("revision", 1)
            val response =
                JSONObject()
                    .put(
                        "snapshot",
                        JSONObject()
                            .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                            .put("projects", JSONArray().put(project)),
                    )
                    .put("rows", JSONArray())
                    .put(
                        "project_picker",
                        JSONObject().put("project", JSONObject().put("has_logo", true)),
                    )
            factory.reply("POST " + Api.VIEW_PATH, 200, response.toString())
            factory.reply(
                "GET /v1/projects/project",
                200,
                JSONObject(project.toString())
                    .put("logo", JSONObject().put("png_base64", "logo"))
                    .toString(),
            )
            factory.reply(
                "GET /v1/model-settings",
                200,
                JSONObject().put("accesses", JSONArray()).toString(),
            )
            val api = Api(factory.endpoint(), "test")
            for (scope in listOf("metadata", "tasks", "overview")) {
                val view = api.view(JSONObject().put("view", scope))
                val metadata = view.snapshot.getJSONArray("projects").getJSONObject(0)
                assertEquals("logo", metadata.getJSONObject("logo").getString("png_base64"))
                assertFalse(metadata.has("_metadata"))
                assertNotNull(view.projectPicker)
            }
            assertEquals(3, factory.count("POST " + Api.VIEW_PATH))
            assertEquals(1, factory.count("GET /v1/projects/project"))
            assertEquals(1, factory.count("GET /v1/model-settings"))
        }
    }

    @Test
    fun onePagePreservesCursorWithoutFetchingHistory() {
        DelayedFactory().use { factory ->
            val row =
                JSONObject()
                    .put("id", "intent")
                    .put("preview", "Preview")
                    .put("status", "draft")
                    .put("has_prompt", true)
                    .put("attachment_count", 7)
            val cursor = JSONObject().put("sort_key", 42).put("id", "intent")
            factory.reply(
                "POST " + Api.VIEW_PATH,
                200,
                JSONObject()
                    .put(
                        "snapshot",
                        JSONObject()
                            .put("tickets", JSONArray())
                            .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY)),
                    )
                    .put("rows", JSONArray().put(row))
                    .put("next", cursor)
                    .toString(),
            )
            val api = Api(factory.endpoint(), "test")
            val query =
                JSONObject()
                    .put("view", "tasks")
                    .put("project", "project")
                    .put("q", "search")
                    .put("bucket", "draft")
            val page = api.view(query)
            assertEquals(1, factory.count("POST " + Api.VIEW_PATH).toLong())
            assertEquals(42, requireNotNull(page.next).getLong("sort_key"))
            assertEquals("search", page.query.getString("q"))
            val metadata = requireNotNull(page.rows).getJSONObject(0)
            assertFalse(metadata.has("_metadata"))
            assertFalse(metadata.has("prompt"))
            assertFalse(metadata.has("description"))
            assertEquals("Preview", IntentText.preview(metadata))
            assertEquals("", IntentText.prompt(metadata))
            assertEquals(7, metadata.getInt("attachment_count").toLong())
            assertFalse(metadata.has("files"))
        }
    }

    @Test
    fun unsupportedServerDoesNotFallBackToFullSnapshot() {
        DelayedFactory().use { factory ->
            factory.reply("POST " + Api.VIEW_PATH, 404, "{}")
            try {
                Api(factory.endpoint(), "test").view(JSONObject().put("view", "overview"))
                fail("An incompatible server must be reported")
            } catch (failure: Api.HttpFailure) {
                assertEquals(404, failure.status.toLong())
            }
            assertEquals(1, factory.count("POST " + Api.VIEW_PATH).toLong())
            assertEquals(0, factory.count("GET /v1/desktop/snapshot").toLong())
            assertEquals(0, factory.count("GET /v1/snapshot").toLong())
        }
    }

    @Test
    fun oversizedViewIsRejectedBeforeParsing() {
        DelayedFactory().use { factory ->
            factory.reply(
                "POST " + Api.VIEW_PATH,
                200,
                JSONObject()
                    .put("snapshot", JSONObject().put("unexpected", "x".repeat(200001)))
                    .toString(),
            )
            try {
                Api(factory.endpoint(), "test").view(JSONObject().put("view", "overview"))
                fail("Uncompressed list budget must be enforced")
            } catch (failure: Exception) {
                assertTrue(requireNotNull(failure.message).contains("Groessenlimit"))
            }
        }
    }

    @Test
    fun missingCapabilityAndUnknownStateNeverBecomeQueued() {
        DelayedFactory().use { factory ->
            val snapshot = JSONObject().put("tickets", JSONArray())
            for (scenario in 0..2) {
                if (scenario > 0) {
                    snapshot.put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    snapshot.put(
                        "tickets",
                        JSONArray()
                            .put(
                                if (scenario == 1) JSONObject().put("status", "future_state")
                                else JSONObject()
                            ),
                    )
                }
                factory.reply(
                    "POST " + Api.VIEW_PATH,
                    200,
                    JSONObject().put("snapshot", snapshot).toString(),
                )
                try {
                    Api(factory.endpoint(), "test").view(JSONObject().put("view", "overview"))
                    fail("Incompatible response accepted")
                } catch (expected: IntentFlow.IncompatibleServer) {
                    assertTrue(requireNotNull(expected.message).contains(IntentState.CAPABILITY))
                }
            }
            assertEquals(0, factory.count("GET /v1/desktop/snapshot").toLong())
            assertEquals(0, factory.count("GET /v1/snapshot").toLong())
        }
    }
}
