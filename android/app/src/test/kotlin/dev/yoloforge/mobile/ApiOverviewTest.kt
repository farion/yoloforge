package dev.yoloforge.mobile

import java.io.IOException
import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ApiOverviewTest {
    @Test
    fun overviewCollectsAllPagesWithoutChangingTheNavigationQuery() {
        val query = JSONObject().put("view", "overview").put("project", "selected")
        val requests = ArrayList<Long>()
        val board = Api.readView(query, Api.ViewReader { request: JSONObject? ->
            assertEquals("selected", requireNotNull(request).getString("project"))
            val cursor = requireNotNull(request).optLong("before_key", 6)
            requests.add(cursor)
            val last = cursor.toInt() - 1
            ApiOverviewTest.Companion.page(cursor.toInt(), last, last > 1)
        })
        assertEquals(mutableListOf<Long>(6L, 5L, 4L, 3L, 2L), requests)
        val rows = board.getJSONArray("rows")
        assertEquals(6, rows.length().toLong())
        assertEquals("intent-1", rows.getJSONObject(5).getString("id"))
        assertEquals(5, board.getJSONObject("snapshot").getJSONArray("commands").length().toLong())
        assertEquals(
            "run-1",
            board.getJSONObject("snapshot").getJSONObject("intent_routing_commands")
                .getString("intent-1")
        )
        val integrations =
            board.getJSONObject("snapshot").getJSONObject("intent_integration_activity")
        assertEquals(5, integrations.length().toLong())
        assertEquals("merge-5", integrations.getJSONObject("intent-5").getString("command"))
        assertEquals("merge-1", integrations.getJSONObject("intent-1").getString("command"))
        assertEquals(
            "$ git merge-tree base source",
            integrations.getJSONObject("intent-1").getJSONArray("git_commands").getString(0)
        )
        assertEquals(
            5,
            board.getJSONObject("snapshot").getJSONObject("session_states").length().toLong()
        )
        assertEquals(
            "recovering",
            board.getJSONObject("snapshot").getJSONObject("session_states").getJSONObject("run-1")
                .getString("kind")
        )
        assertTrue(board.isNull("next"))
        assertFalse(query.has("before_key"))
    }

    @Test
    fun taskListStillReadsOnlyTheRequestedPage() {
        val result =
            Api.readView(JSONObject().put("view", "tasks"), Api.ViewReader { request: JSONObject? ->
                assertFalse(requireNotNull(request).has("before_key"))
                ApiOverviewTest.Companion.page(6, 5, true)
            })
        assertFalse(result.isNull("next"))
        assertEquals(2, result.getJSONArray("rows").length().toLong())
    }

    @Test(expected = IOException::class)
    fun repeatedOverviewCursorFailsInsteadOfLooping() {
        Api.readView(
            JSONObject().put("view", "overview"),
            Api.ViewReader { request: JSONObject? -> ApiOverviewTest.Companion.page(6, 5, true) })
    }

    @Test
    fun logosLoadForUnselectedProjectsAndAreCachedOnlyAtTheMatchingRevision() {
        val api = Api("http://localhost", null)
        val active = JSONObject().put("id", "active").put("revision", 1)
        val other = JSONObject().put("id", "other").put("revision", 2)
        val projects = JSONArray().put(active).put(other)
        val picker = JSONObject().put("active", JSONObject().put("has_logo", false))
            .put("other", JSONObject().put("has_logo", true))
        val logo = JSONObject().put("png_base64", "test artwork")
        api.attachPickerArtwork(projects, picker, Api.ProjectReader { id: String? ->
            assertEquals("other", id)
            JSONObject().put("id", id).put("revision", 2).put("logo", logo)
        })
        assertSame(logo, other.getJSONObject("logo"))
        assertFalse(active.has("logo"))
        other.remove("logo")
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? -> throw AssertionError("Expected cached artwork") })
        assertSame(logo, other.getJSONObject("logo"))
        other.remove("logo")
        other.put("revision", 3)
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? ->
                JSONObject().put("id", id).put("revision", 2).put("logo", logo)
            })
        assertFalse(other.has("logo"))
        picker.getJSONObject("other").put("has_logo", false)
        api.attachPickerArtwork(
            projects,
            picker,
            Api.ProjectReader { id: String? -> throw AssertionError("Project has no artwork") })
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
        api.attachPickerArtwork(projects, null, Api.ProjectReader { id: String? ->
            reads.add(requireNotNull(id))
            val inactive = id == "other"
            JSONObject().put("id", id).put("revision", if (inactive) 2 else 1)
                .put("logo", if (inactive) logo else null)
        })
        assertEquals(mutableListOf<String>("active", "other"), reads)
        assertSame(logo, other.getJSONObject("logo"))
        assertFalse(active.has("logo"))

        other.remove("logo")
        api.attachPickerArtwork(
            projects,
            JSONObject(),
            Api.ProjectReader { id: String? -> throw AssertionError("Expected cached result") })
        assertSame(logo, other.getJSONObject("logo"))
        other.remove("logo")
        other.put("revision", 3)
        api.attachPickerArtwork(projects, null, Api.ProjectReader { id: String? ->
            assertEquals("other", id)
            JSONObject().put("id", id).put("revision", 3)
        })
        assertFalse(other.has("logo"))
    }

    companion object {
        private fun page(first: Int, last: Int, more: Boolean): JSONObject {
            val rows = JSONArray()
            for (i in first downTo last) rows.put(JSONObject().put("id", "intent-" + i))
            return JSONObject().put("rows", rows)
                .put(
                    "snapshot", JSONObject().put("boot_id", "factory")
                        .put("commands", JSONArray().put(JSONObject().put("id", "run-" + last)))
                        .put(
                            "session_states",
                            JSONObject().put("run-" + last, JSONObject().put("kind", "recovering"))
                        )
                        .put(
                            "intent_routing_commands",
                            JSONObject().put("intent-" + last, "run-" + last)
                        )
                        .put(
                            "intent_integration_activity", JSONObject().put(
                                "intent-" + last,
                                JSONObject().put("command", "merge-" + last).put(
                                    "git_commands",
                                    JSONArray().put("$ git merge-tree base source")
                                )
                            )
                        )
                )
                .put(
                    "next",
                    if (more) JSONObject().put("sort_key", last)
                        .put("id", "intent-" + last) else JSONObject.NULL
                )
        }

    }
}

