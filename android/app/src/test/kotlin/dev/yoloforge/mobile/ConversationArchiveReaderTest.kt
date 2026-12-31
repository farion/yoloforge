package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConversationArchiveReaderTest {
    private val path = "/v1/commands/run/archive/window?conversation=true"

    private fun page(
        sequence: Long,
        before: Long,
        complete: Boolean,
        vararg entries: JSONObject,
    ): String =
        JSONObject()
            .put("next_after", sequence)
            .put("next_before", before)
            .put("status", JSONObject().put("final_scan_complete", complete))
            .put("entries", JSONArray(entries.toList()))
            .toString()

    private fun entry(id: String, sequence: Long, text: String) =
        JSONObject()
            .put("sequence", sequence)
            .put("message", JSONObject().put("id", id).put("type", "assistant").put("text", text))

    @Test
    fun liveArchiveDuringInitialLoadJoinsTheDocumentBeforePublication() {
        ArchiveHttpFixture().use { http ->
            val model = ConversationViewModel(androidx.lifecycle.SavedStateHandle())
            val state = model.intentHistory("factory/intent")
            state.beginDocument()
            model.archiveChanged(
                "factory",
                "run",
                JSONObject(page(2, 0, false, entry("live", 2, "live"))),
            )
            val archive = JSONObject(page(1, 0, false, entry("first", 1, "first")))
            val document =
                state.reader.document(
                    http.client,
                    listOf("run"),
                    JSONObject().put("run", archive),
                    emptyList(),
                )
            model.archiveChanged(
                "factory",
                "run",
                JSONObject(page(3, 0, true, entry("last", 3, "last"))),
            )
            assertNull(state.page)
            state.publish(document)
            assertEquals(
                listOf("first", "live", "last"),
                state.page!!.messages.map { it.value.getString("id") },
            )
            assertEquals(0, http.count(path))
        }
    }

    @Test
    fun completedCachedHistoryDoesNotIssueAnotherStatusOrArchiveRequest() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, json = page(1, 0, true, entry("answer", 1, "full response")))
            val reader = ConversationArchiveReader()
            val first = reader.read(http.client, listOf("run"), false, "")
            val again = reader.read(http.client, listOf("run"), false, "")
            assertEquals(1, http.count(path))
            assertTrue(reader.finalScanComplete("run"))
            assertSame(first.messages[0], again.messages[0])
            assertEquals("full response", again.messages[0].value.getString("text"))
            assertEquals(0, http.count("/v1/health"))
            assertEquals(0, http.count("/v1/desktop/view"))
        }
    }

    @Test
    fun olderPaginationPreservesExistingRowsAndAllNativeToolAndAttachmentFields() {
        ArchiveHttpFixture().use { http ->
            val native = entry("new", 10, "newest")
            val parts =
                JSONArray()
                    .put(
                        JSONObject()
                            .put("type", "tool")
                            .put("name", "custom")
                            .put(
                                "input",
                                JSONObject().put("not-understood-by-ui", "retain verbatim"),
                            )
                    )
            native
                .getJSONObject("message")
                .put("content", parts)
                .put(
                    "files",
                    JSONArray().put(JSONObject().put("name", "note.txt").put("mime", "text/plain")),
                )
            http.reply(path, json = page(10, 5, true, native))
            http.reply("$path&before=5", json = page(10, 0, true, entry("old", 2, "older")))
            val reader = ConversationArchiveReader()
            val first = reader.read(http.client, listOf("run"), false, "")
            assertTrue(first.hasOlder)
            val older = reader.older(http.client)
            assertEquals(listOf("old", "new"), older.messages.map { it.value.getString("id") })
            assertEquals(
                parts.toString(),
                older.messages[1].value.getJSONArray("content").toString(),
            )
            assertEquals(
                "note.txt",
                older.messages[1].value.getJSONArray("files").getJSONObject(0).getString("name"),
            )
            assertFalse(older.hasOlder)
            assertEquals(1, http.count("$path&before=5"))
        }
    }

    @Test
    fun aNonAdvancingDeltaCannotSpinOrDiscardPreviouslyVisibleContent() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, json = page(10, 0, true, entry("answer", 10, "retain")))
            http.reply(
                "$path&after=10",
                json =
                    JSONObject()
                        .put("next_after", 10)
                        .put("more_newer", true)
                        .put("entries", JSONArray())
                        .toString(),
            )
            val reader = ConversationArchiveReader()
            reader.read(http.client, listOf("run"), false, "")
            val failedRefresh = reader.read(http.client, listOf("run"), true, "")
            assertEquals("retain", failedRefresh.messages[0].value.getString("text"))
            assertFalse(failedRefresh.confirmedEmpty)
            assertEquals(1, http.count("$path&after=10"))
        }
    }

    @Test
    fun oldServerUsesBoundedExcerptWithoutReplayingTheWholeArchive() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, 404, "{}")
            http.reply(
                "/v1/commands/run/excerpt",
                json =
                    JSONObject()
                        .put(
                            "messages",
                            JSONArray()
                                .put(JSONObject().put("id", "sample").put("text", "bounded sample")),
                        )
                        .toString(),
            )
            val rows = ConversationArchiveReader().read(http.client, listOf("run"), false, "")
            assertEquals("bounded sample", rows.messages[0].value.getString("text"))
            assertFalse(rows.hasOlder)
            assertEquals(1, http.count(path))
            assertEquals(1, http.count("/v1/commands/run/excerpt"))
            assertEquals(0, http.count("/v1/commands/run/archive"))
        }
    }

    @Test
    fun unifiedDocumentContainsEveryRunAndSubagentWithoutPagingOrJumpRequests() {
        ArchiveHttpFixture().use { http ->
            val sources = listOf("first", "target", "gap", "latest")
            fun path(id: String) = "/v1/commands/$id/archive/window?conversation=true"
            val archives = JSONObject()
            sources.forEachIndexed { index, id ->
                val body =
                    if (id == "gap")
                        "<background-result kind=\"subagent\">Entire result</background-result>"
                    else id
                val row = entry("$id-answer", index + 1L, body)
                if (id == "gap") row.getJSONObject("message").put("type", "user")
                archives.put(id, JSONObject(page(index + 1L, 0, true, row)))
            }
            val reader = ConversationArchiveReader(readPrompts = true, unified = true)
            val started = System.nanoTime()
            val document = reader.document(http.client, sources, archives, emptyList())
            assertTrue(System.nanoTime() - started < 1_000_000_000L)
            assertTrue(sources.all(reader::hasSource))
            assertFalse(reader.hasSource("unrelated"))
            assertFalse(document.hasOlder)
            assertEquals(
                sources.map { "$it-answer" },
                document.messages.map { it.value.getString("id") },
            )
            assertEquals(
                "<background-result kind=\"subagent\">Entire result</background-result>",
                document.messages[2].value.getString("text"),
            )
            assertEquals(4, requireNotNull(reader.cached()).messages.size)
            assertFalse(reader.older(http.client).hasOlder)
            sources.forEach { assertEquals(0, http.count(path(it))) }
        }
    }

    @Test
    fun incompleteDocumentCannotBePublishedAsCompleteHistory() {
        ArchiveHttpFixture().use { http ->
            val reader = ConversationArchiveReader(unified = true)
            val archives =
                JSONObject().put("run", JSONObject(page(10, 5, true, entry("tail", 10, "tail"))))
            assertThrows(IllegalStateException::class.java) {
                reader.document(http.client, listOf("run"), archives, emptyList())
            }
        }
    }
}
