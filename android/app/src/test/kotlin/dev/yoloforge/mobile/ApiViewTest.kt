package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ApiViewTest {
    private fun row(id: String = "intent") =
        JSONObject()
            .put("id", id)
            .put("project_id", "project")
            .put("revision", 2)
            .put("status", "backlog")
            .put("title", "Technical title")
            .put("has_prompt", true)
            .put("preview", "Truncated preview …")
            .put("attachment_count", 7)

    private fun response(rows: JSONArray = JSONArray().put(row())) =
        JSONObject()
            .put(
                "snapshot",
                JSONObject().put("server_capabilities", JSONArray().put(IntentState.CAPABILITY)),
            )
            .put("rows", rows)

    @Test
    fun listRowsRemainTheExactUnmodifiedApiObjects() {
        val response = response()
        val before = response.toString()
        val view = ApiView(response, JSONObject().put("view", "tasks"))
        view.validate()
        assertSame(response, view.response)
        assertSame(response.getJSONObject("snapshot"), view.snapshot)
        assertSame(response.getJSONArray("rows"), view.rows)
        val row = view.flow().find("tickets", "intent")!!
        assertSame(response.getJSONArray("rows").getJSONObject(0), row)
        assertEquals(7, row.getInt("attachment_count"))
        assertEquals("Truncated preview …", IntentText.preview(row))
        assertEquals("", IntentText.prompt(row))
        for (field in listOf("description", "prompt", "_metadata", "images", "files")) assertFalse(
            row.has(field)
        )
        assertEquals(before, response.toString())
        assertFalse(view.snapshot.has("tickets"))
    }

    @Test
    fun emptyPageDoesNotResurrectTicketsFromSnapshotContext() {
        val response = response(JSONArray())
        response.getJSONObject("snapshot").put("tickets", JSONArray().put(row("stale")))
        val view = ApiView(response, JSONObject().put("view", "overview"))
        assertTrue(view.flow().list("tickets").isEmpty())
        assertNull(view.flow().find("tickets", "stale"))
    }

    @Test
    fun activeMembershipFollowsOnlyTheMatchingDetailRevision() {
        val metadata = row().put("status", "done").put("revision", 2).put("keep_active", true)
        val view = ApiView(response(JSONArray().put(metadata)), JSONObject().put("view", "intent"))
        view.fullIntent = JSONObject().put("id", "intent").put("status", "done").put("revision", 2)
        assertEquals(IntentFlow.CURRENT, view.flow().bucket(view.intents().single()))
        view.fullIntent = JSONObject().put("id", "intent").put("status", "done").put("revision", 3)
        assertEquals(IntentFlow.ARCHIVE, view.flow().bucket(view.intents().single()))
    }

    @Test
    fun selectedIntentAlsoUsesMetadataUntilTheExistingDetailReadCompletes() {
        val response = response()
        val view = ApiView(response, JSONObject().put("view", "intent").put("intent", "intent"))
        val metadata = view.flow().find("tickets", "intent")!!
        assertEquals("", IntentText.prompt(metadata))
        val full =
            JSONObject()
                .put("id", "intent")
                .put("status", "backlog")
                .put("prompt", "Complete prompt, not truncated")
                .put("images", JSONArray())
        view.fullIntent = full
        assertSame(full, view.flow().find("tickets", "intent"))
        assertEquals(
            "Complete prompt, not truncated",
            IntentText.prompt(view.flow().find("tickets", "intent")!!),
        )
        assertSame(metadata, view.rows!!.getJSONObject(0))
        assertFalse(metadata.has("prompt"))
        // A fresh API page must not keep an older full record or its list index.
        val refreshed = ApiView(response(), view.query)
        assertNull(refreshed.fullIntent)
        assertEquals("", IntentText.prompt(refreshed.flow().find("tickets", "intent")!!))
    }

    @Test
    fun promptPresenceAndTitleDoNotDependOnInventedPromptText() {
        val metadata = row()
        assertTrue(IntentText.hasPrompt(metadata))
        assertTrue(IntentFlow.analyzing(metadata))
        assertEquals("Intent wird bearbeitet...", IntentText.title(metadata))
        metadata.put("has_prompt", false)
        assertFalse(IntentFlow.analyzing(metadata))
        assertEquals("Technical title", IntentText.title(metadata))
        metadata.put("intent_title", "User title")
        assertEquals("User title", IntentText.title(metadata))
        assertEquals("", IntentText.prompt(metadata))
    }

    @Test
    fun fullLegacyIntentTextRetainsItsDisplayFallbacks() {
        val detail =
            JSONObject()
                .put("prompt", "Full prompt")
                .put("description", "Description")
                .put("title", "Title")
        assertEquals("Full prompt", IntentText.prompt(detail))
        detail.put("prompt", JSONObject.NULL)
        assertEquals("Description", IntentText.prompt(detail))
        detail.put("description", " ")
        assertEquals("Title", IntentText.prompt(detail))
        assertEquals("Title", IntentText.preview(detail))
    }

    @Test
    fun nativeCursorsCountsNavigationAndQueryStayOutsideContext() {
        val response = response()
        val next = JSONObject().put("sort_key", 42).put("id", "next")
        val counts = JSONArray().put(JSONObject().put("project_id", "project").put("draft", 8))
        val navigation =
            JSONObject().put("project_id", "project").put("overview_attention", "working")
        val picker = JSONObject().put("project", JSONObject().put("overview_attention", "blocked"))
        response
            .put("next", next)
            .put("next_sequence", 64)
            .put("counts", counts)
            .put("navigation", navigation)
            .put("project_picker", picker)
            .put("runner_offline", true)
        val query = JSONObject().put("view", "tasks").put("q", "search").put("before_id", "old")
        val view = ApiView(response, query)
        query.put("before_id", "new").put("q", "changed")
        assertEquals("old", view.query.getString("before_id"))
        assertEquals("search", view.query.getString("q"))
        assertSame(next, view.next)
        assertEquals(64L, view.nextSequence)
        assertSame(counts, view.response.getJSONArray("counts"))
        assertSame(navigation, view.navigation)
        assertSame(picker, view.projectPicker)
        assertEquals(IntentFlow.OverviewAttention.BLOCKED, view.flow().overviewAttention("project"))
        for (field in
            listOf(
                "_query",
                "_page",
                "_sequence",
                "_counts",
                "_navigation",
                "_project_picker",
                "_runner_offline",
            )) assertFalse(view.snapshot.has(field))
        response.put("next", JSONObject.NULL).put("next_sequence", JSONObject.NULL)
        assertNull(view.next)
        assertNull(view.nextSequence)
    }

    @Test
    fun unknownListStateIsRejectedEvenWhenSnapshotTicketsAreEmpty() {
        val view =
            ApiView(response(JSONArray().put(row().put("status", "future_state"))), JSONObject())
        try {
            view.validate()
            fail("Unknown API list state must not be accepted")
        } catch (_: IntentFlow.IncompatibleServer) {}
    }

    @Test
    fun contextUpdatesReplaceNativeRowsByRevisionAndInvalidateOlderDetails() {
        val view = ApiView(response(), JSONObject().put("view", "intent"))
        val detail = JSONObject().put("id", "intent").put("revision", 2).put("prompt", "Full")
        view.fullIntent = detail
        view.observeIntent(row().put("revision", 1))
        assertSame(detail, view.flow().find("tickets", "intent"))
        val newer = row().put("revision", 3).put("status", "in_progress")
        view.observeIntent(newer)
        assertSame(newer, view.flow().find("tickets", "intent"))
        assertNull(view.fullIntent)
        view.observeIntent(row().put("revision", 1))
        assertSame(newer, view.rows!!.getJSONObject(0))
        assertFalse(newer.has("prompt"))
    }

    @Test
    fun equalRevisionQuestionHeadersDoNotReplaceFullContextWithoutMetadataMarkers() {
        val detail =
            JSONObject()
                .put("id", "question")
                .put("revision", 2)
                .put("state", "open")
                .put(
                    "external",
                    JSONObject()
                        .put("kind", "form")
                        .put(
                            "payload",
                            JSONObject()
                                .put("fields", JSONArray().put(JSONObject().put("name", "answer"))),
                        ),
                )
        val header = JSONObject().put("id", "question").put("revision", 2).put("state", "open")
        val context = JSONObject().put("questions", JSONArray().put(detail))
        val snapshot = JSONObject().put("questions", JSONArray().put(header))
        IntentSessionContext.apply(snapshot, context, false)
        assertSame(detail, snapshot.getJSONArray("questions").getJSONObject(0))
        header.put("revision", 3).put("state", "answered")
        snapshot.put("questions", JSONArray().put(header))
        IntentSessionContext.apply(snapshot, context, false)
        assertSame(header, snapshot.getJSONArray("questions").getJSONObject(0))
        assertFalse(header.has("_metadata"))
    }
}
