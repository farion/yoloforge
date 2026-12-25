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
    fun onePagePreservesCursorWithoutFetchingHistory() {
        DelayedFactory().use { factory ->
            val row = JSONObject().put("id", "intent").put("preview", "Preview")
                .put("status", "draft").put("has_prompt", true).put("attachment_count", 7)
            val cursor = JSONObject().put("sort_key", 42).put("id", "intent")
            factory.reply(
                "POST " + Api.VIEW_PATH, 200, JSONObject()
                    .put(
                        "snapshot", JSONObject().put("tickets", JSONArray())
                            .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                    )
                    .put("rows", JSONArray().put(row)).put("next", cursor).toString()
            )
            val api = Api(factory.endpoint(), "test")
            val query = JSONObject().put("view", "tasks").put("project", "project")
                .put("q", "search").put("bucket", "draft")
            val page = api.view(query)
            assertEquals(1, factory.count("POST " + Api.VIEW_PATH).toLong())
            assertEquals(42, page.getJSONObject("_page").getLong("sort_key"))
            assertEquals("search", page.getJSONObject("_query").getString("q"))
            assertTrue(page.getJSONArray("tickets").getJSONObject(0).getBoolean("_metadata"))
            assertEquals(
                7,
                page.getJSONArray("tickets").getJSONObject(0).getInt("attachment_count").toLong()
            )
            assertFalse(page.getJSONArray("tickets").getJSONObject(0).has("files"))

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
                "POST " + Api.VIEW_PATH, 200, JSONObject().put(
                    "snapshot",
                    JSONObject().put("unexpected", "x".repeat(200001))
                ).toString()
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
                        JSONArray().put(
                            if (scenario == 1) JSONObject().put(
                                "status",
                                "future_state"
                            ) else JSONObject()
                        )
                    )
                }
                factory.reply(
                    "POST " + Api.VIEW_PATH,
                    200,
                    JSONObject().put("snapshot", snapshot).toString()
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

