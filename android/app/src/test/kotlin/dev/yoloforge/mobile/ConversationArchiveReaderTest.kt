package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConversationArchiveReaderTest {
    private val path = "/v1/commands/run/archive/window?conversation=true"

    private fun page(sequence: Long, before: Long, complete: Boolean, vararg entries: JSONObject): String = JSONObject()
        .put("next_after", sequence).put("next_before", before)
        .put("status", JSONObject().put("final_scan_complete", complete))
        .put("entries", JSONArray(entries.toList())).toString()

    private fun entry(id: String, sequence: Long, text: String) = JSONObject()
        .put("sequence", sequence)
        .put("message", JSONObject().put("id", id).put("type", "assistant").put("text", text))

    @Test
    fun completedCachedHistoryDoesNotIssueAnotherStatusOrArchiveRequest() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, json = page(1, 0, true, entry("answer", 1, "full response")))
            val reader = ConversationHistory.Reader()
            val first = reader.read(http.client, listOf("run"), false, "")
            val again = reader.read(http.client, listOf("run"), false, "")
            assertEquals(1, http.count(path))
            assertTrue(reader.finalScanComplete("run"))
            assertSame(first.messages()[0], again.messages()[0])
            assertEquals("full response", again.messages()[0].value().getString("text"))
            assertEquals(0, http.count("/v1/health"))
            assertEquals(0, http.count("/v1/desktop/view"))
        }
    }

    @Test
    fun olderPaginationPreservesExistingRowsAndAllNativeToolAndAttachmentFields() {
        ArchiveHttpFixture().use { http ->
            val native = entry("new", 10, "newest")
            val parts = JSONArray().put(JSONObject().put("type", "tool").put("name", "custom")
                .put("input", JSONObject().put("not-understood-by-ui", "retain verbatim")))
            native.getJSONObject("message").put("content", parts)
                .put("files", JSONArray().put(JSONObject().put("name", "note.txt").put("mime", "text/plain")))
            http.reply(path, json = page(10, 5, true, native))
            http.reply("$path&before=5", json = page(10, 0, true, entry("old", 2, "older")))
            val reader = ConversationHistory.Reader()
            val first = reader.read(http.client, listOf("run"), false, "")
            assertTrue(first.hasOlder())
            val older = reader.older(http.client)
            assertEquals(listOf("old", "new"), older.messages().map { it.value().getString("id") })
            assertEquals(parts.toString(), older.messages()[1].value().getJSONArray("content").toString())
            assertEquals("note.txt", older.messages()[1].value().getJSONArray("files").getJSONObject(0).getString("name"))
            assertFalse(older.hasOlder())
            assertEquals(1, http.count("$path&before=5"))
        }
    }

    @Test
    fun aNonAdvancingDeltaCannotSpinOrDiscardPreviouslyVisibleContent() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, json = page(10, 0, true, entry("answer", 10, "retain")))
            http.reply("$path&after=10", json = JSONObject().put("next_after", 10)
                .put("more_newer", true).put("entries", JSONArray()).toString())
            val reader = ConversationHistory.Reader()
            reader.read(http.client, listOf("run"), false, "")
            val failedRefresh = reader.read(http.client, listOf("run"), true, "")
            assertEquals("retain", failedRefresh.messages()[0].value().getString("text"))
            assertFalse(failedRefresh.confirmedEmpty())
            assertEquals(1, http.count("$path&after=10"))
        }
    }

    @Test
    fun oldServerUsesBoundedExcerptWithoutReplayingTheWholeArchive() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, 404, "{}")
            http.reply("/v1/commands/run/excerpt", json = JSONObject().put("messages",
                JSONArray().put(JSONObject().put("id", "sample").put("text", "bounded sample"))).toString())
            val rows = ConversationHistory.Reader().read(http.client, listOf("run"), false, "")
            assertEquals("bounded sample", rows.messages()[0].value().getString("text"))
            assertFalse(rows.hasOlder())
            assertEquals(1, http.count(path))
            assertEquals(1, http.count("/v1/commands/run/excerpt"))
            assertEquals(0, http.count("/v1/commands/run/archive"))
        }
    }

    @Test
    fun unifiedJumpLoadsOnlyTheTargetAndUpwardPagingContinuesBeforeThatSection() {
        ArchiveHttpFixture().use { http ->
            val sources = listOf("first", "target", "gap", "latest")
            fun path(id: String) = "/v1/commands/$id/archive/window?conversation=true"
            http.reply(path("latest"), json = page(40, 35, true, entry("latest-answer", 40, "latest")))
            http.reply(path("target"), json = page(20, 15, true, entry("target-answer", 20, "target")))
            http.reply("${path("target")}&before=15", json = page(20, 0, true, entry("target-start", 10, "start")))
            http.reply(path("first"), json = page(5, 0, true, entry("first-answer", 5, "first")))
            val reader = ConversationHistory.Reader(unified = true)
            reader.read(http.client, sources, false, "")
            assertEquals(setOf("latest"), reader.loadedSources())
            val jumped = reader.openAt(http.client, sources, "target")
            assertEquals(setOf("target", "latest"), reader.loadedSources())
            assertEquals(0, http.count(path("first")))
            assertEquals(0, http.count(path("gap")))
            assertEquals(listOf("target-answer", "latest-answer"), jumped.messages().map { it.value().getString("id") })
            reader.older(http.client)
            assertEquals(1, http.count("${path("target")}&before=15"))
            assertEquals(0, http.count("${path("latest")}&before=35"))
            reader.older(http.client)
            assertEquals(1, http.count(path("first")))
            assertEquals(0, http.count(path("gap")))
            reader.openAt(http.client, sources, "target")
            assertEquals(1, http.count(path("target")))
        }
    }
}
