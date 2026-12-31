package dev.yoloforge.mobile

import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ApiOverviewTest {
    @Test
    fun onlyFactoryNotFoundForTheSelectedChatEndsNavigation() {
        val query = JSONObject().put("view", "intent").put("direct", "chat-id")
        val missing =
            """{"code":"not_found","message":"Requested aggregate not found","request_id":"request"}"""
        fun failure(body: String) =
            ArchiveHttpFixture().use { http ->
                http.reply(Api.VIEW_PATH, 404, body)
                assertThrows(Api.HttpFailure::class.java) {
                    http.client.request("POST", Api.VIEW_PATH, query)
                }
            }
        assertEquals("chat-id", (failure(missing) as Api.MissingChat).id)
        assertFalse(failure("<html>404</html>") is Api.MissingChat)
        assertFalse(failure("""{"code":"not_found"}""") is Api.MissingChat)
        query.put("intent", "ticket")
        assertFalse(failure(missing) is Api.MissingChat)
    }

    @Test
    fun overviewReadsOneCompleteBoardAndRefreshDropsRemovedTickets() {
        val query = JSONObject().put("view", "overview").put("project", "selected")
        var requests = 0
        val complete = page(250, 1, false)
        val board =
            Api.readView(
                query,
                Api.ViewReader { request: JSONObject? ->
                    assertEquals("selected", requireNotNull(request).getString("project"))
                    assertFalse(request.has("before_key"))
                    requests++
                    complete
                },
            )
        assertEquals(1, requests)
        assertSame(complete, board)
        val rows = board.getJSONArray("rows")
        assertEquals(250, rows.length().toLong())
        assertEquals("intent-1", rows.getJSONObject(249).getString("id"))
        assertEquals(1, board.getJSONObject("snapshot").getJSONArray("commands").length().toLong())
        assertEquals(
            "run-1",
            board
                .getJSONObject("snapshot")
                .getJSONObject("intent_routing_commands")
                .getString("intent-1"),
        )
        val integrations =
            board.getJSONObject("snapshot").getJSONObject("intent_integration_activity")
        assertEquals(1, integrations.length().toLong())
        assertEquals("merge-1", integrations.getJSONObject("intent-1").getString("command"))
        assertEquals(
            "$ git merge-tree base source",
            integrations.getJSONObject("intent-1").getJSONArray("git_commands").getString(0),
        )
        assertEquals(
            1,
            board.getJSONObject("snapshot").getJSONObject("session_states").length().toLong(),
        )
        assertEquals(
            "recovering",
            board
                .getJSONObject("snapshot")
                .getJSONObject("session_states")
                .getJSONObject("run-1")
                .getString("kind"),
        )
        assertTrue(board.isNull("next"))
        assertFalse(query.has("before_key"))
        val refreshed = Api.readView(query, Api.ViewReader { page(250, 2, false) })
        assertEquals(249, refreshed.getJSONArray("rows").length().toLong())
        assertFalse(
            refreshed
                .getJSONObject("snapshot")
                .getJSONObject("intent_routing_commands")
                .has("intent-1")
        )
        assertEquals("intent-2", refreshed.getJSONArray("rows").getJSONObject(248).getString("id"))
    }

    @Test
    fun taskListStillReadsOnlyTheRequestedPage() {
        val result =
            Api.readView(
                JSONObject().put("view", "tasks"),
                Api.ViewReader { request: JSONObject? ->
                    assertFalse(requireNotNull(request).has("before_key"))
                    ApiOverviewTest.page(6, 5, true)
                },
            )
        assertFalse(result.isNull("next"))
        assertEquals(2, result.getJSONArray("rows").length().toLong())
    }

    @Test
    fun completeIntentTransportDoesNotCutOffAnOtherwiseCompleteHistory() {
        assertNull(
            ApiHttp.responseLimit("/v1/desktop/intents/intent-id/context?complete=true", null)
        )
        assertEquals(
            16 * 1024 * 1024,
            ApiHttp.responseLimit("/v1/desktop/intents/intent-id/context", null),
        )
        assertEquals(
            16 * 1024 * 1024,
            ApiHttp.responseLimit("/v1/commands/run/archive/window", null),
        )
    }

    @Test
    fun overviewTransportIsNotLimitedByTheOldPageByteBudget() {
        assertNull(ApiHttp.responseLimit(Api.VIEW_PATH, JSONObject().put("view", "overview")))
        for (view in listOf("tasks", "sessions", "intent", "infrastructure")) {
            assertEquals(
                200_000,
                ApiHttp.responseLimit(Api.VIEW_PATH, JSONObject().put("view", view)),
            )
        }
        val bytes = "x".repeat(250_000).toByteArray()
        assertArrayEquals(bytes, ApiHttp.read(bytes.inputStream(), null))
    }

    @Test
    fun logosLoadForUnselectedProjectsAndAreCachedOnlyAtTheMatchingRevision() {
        val api = Api("http://localhost", null)
        val active = JSONObject().put("id", "active").put("revision", 1)
        val other = JSONObject().put("id", "other").put("revision", 2)
        val projects = JSONArray().put(active).put(other)
        val picker =
            JSONObject()
                .put("active", JSONObject().put("has_logo", false))
                .put("other", JSONObject().put("has_logo", true))
        val logo = JSONObject().put("png_base64", "test artwork")
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? ->
                assertEquals("other", id)
                JSONObject().put("id", id).put("revision", 2).put("logo", logo)
            },
        )
        assertSame(logo, other.getJSONObject("logo"))
        assertFalse(active.has("logo"))
        other.remove("logo")
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? -> throw AssertionError("Expected cached artwork") },
        )
        assertSame(logo, other.getJSONObject("logo"))
        other.remove("logo")
        other.put("revision", 3)
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? ->
                JSONObject().put("id", id).put("revision", 2).put("logo", logo)
            },
        )
        assertFalse(other.has("logo"))
        picker.getJSONObject("other").put("has_logo", false)
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? -> throw AssertionError("Project has no artwork") },
        )
        assertFalse(other.has("logo"))
    }

    @Test
    fun missingPickerMetadataLoadsAndCachesArtworkForTheWholeProjectList() {
        val api = Api("http://localhost", null)
        val active = JSONObject().put("id", "active").put("revision", 1)
        val other = JSONObject().put("id", "other").put("revision", 2)
        val projects = JSONArray().put(active).put(other)
        val logo = JSONObject().put("png_base64", "other artwork")
        val reads = ArrayList<String>()
        api.attachPickerArtwork(
            projects,
            null,
            Api.ProjectReader { id: String? ->
                reads.add(requireNotNull(id))
                val inactive = id == "other"
                JSONObject()
                    .put("id", id)
                    .put("revision", if (inactive) 2 else 1)
                    .put("logo", if (inactive) logo else null)
            },
        )
        assertEquals(mutableListOf<String>("active", "other"), reads)
        assertSame(logo, other.getJSONObject("logo"))
        assertFalse(active.has("logo"))

        other.remove("logo")
        api.attachPickerArtwork(
            projects,
            JSONObject(),
            Api.ProjectReader { id: String? -> throw AssertionError("Expected cached result") },
        )
        assertSame(logo, other.getJSONObject("logo"))
        other.remove("logo")
        other.put("revision", 3)
        api.attachPickerArtwork(
            projects,
            null,
            Api.ProjectReader { id: String? ->
                assertEquals("other", id)
                JSONObject().put("id", id).put("revision", 3)
            },
        )
        assertFalse(other.has("logo"))
    }

    companion object {
        private fun page(first: Int, last: Int, more: Boolean): JSONObject {
            val rows = JSONArray()
            for (i in first downTo last) rows.put(JSONObject().put("id", "intent-" + i))
            return JSONObject()
                .put("rows", rows)
                .put(
                    "snapshot",
                    JSONObject()
                        .put("boot_id", "factory")
                        .put("commands", JSONArray().put(JSONObject().put("id", "run-" + last)))
                        .put(
                            "session_states",
                            JSONObject().put("run-" + last, JSONObject().put("kind", "recovering")),
                        )
                        .put(
                            "intent_routing_commands",
                            JSONObject().put("intent-" + last, "run-" + last),
                        )
                        .put(
                            "intent_integration_activity",
                            JSONObject()
                                .put(
                                    "intent-" + last,
                                    JSONObject()
                                        .put("command", "merge-" + last)
                                        .put(
                                            "git_commands",
                                            JSONArray().put("$ git merge-tree base source"),
                                        ),
                                ),
                        ),
                )
                .put(
                    "next",
                    if (more) JSONObject().put("sort_key", last).put("id", "intent-" + last)
                    else JSONObject.NULL,
                )
        }
    }
}
