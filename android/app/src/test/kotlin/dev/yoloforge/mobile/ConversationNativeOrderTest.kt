package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConversationNativeOrderTest {
    private val path = "/v1/commands/run/archive/window?conversation=true"

    private fun ArchiveHttpFixture.replyWithNewTurn() {
        reply(
            "/v1/commands/run/excerpt",
            json =
                """
                    {"messages":[
                        {"id":"new-prompt","type":"user","text":"new"},
                        {"id":"new-answer","type":"assistant","text":"reply"}
                    ]}
                """
                    .trimIndent(),
        )
    }

    private fun row(id: String, sequence: Long, type: String, time: Long? = null) =
        JSONObject()
            .put("sequence", sequence)
            .put("sample_revision", 1)
            .put(
                "message",
                JSONObject()
                    .put("id", id)
                    .put("type", type)
                    .put("text", id)
                    .put("time", JSONObject().put("created", time)),
            )

    private fun page(
        after: Long,
        before: Long,
        positions: Map<Long, Long>,
        vararg rows: JSONObject,
    ): String =
        JSONObject()
            .put("next_after", after)
            .put("latest_sequence", after)
            .put("next_before", before)
            .put("status", JSONObject().put("final_scan_complete", false))
            .put("positions", JSONObject(positions.mapKeys { it.key.toString() }))
            .put("entries", JSONArray(rows.toList()))
            .toString()

    @Test
    fun chatOpensWithAllWindowsAndKeepsTheOriginalLiveCursor() {
        ArchiveHttpFixture().use { http ->
            http.reply(path, json = page(42, 8, mapOf(8L to 3L), row("new", 8, "assistant")))
            http.reply(
                "$path&before=8",
                json = page(50, 23, mapOf(23L to 2L), row("tool", 23, "shell")),
            )
            http.reply(
                "$path&before=23",
                json = page(50, 0, mapOf(28L to 1L), row("old", 28, "user")),
            )
            http.reply(
                "$path&after=42",
                json = page(51, 0, mapOf(51L to 4L), row("live", 51, "assistant")),
            )
            val reader =
                ConversationViewModel(androidx.lifecycle.SavedStateHandle()).history("chat")
            val first = reader.read(http.client, listOf("run"), false, "")
            assertFalse(first.hasOlder)
            assertEquals(
                listOf("old", "tool", "new"),
                first.messages.map { it.value.getString("id") },
            )
            assertEquals(
                "live",
                reader
                    .read(http.client, listOf("run"), true, "")
                    .messages
                    .last()
                    .value
                    .getString("id"),
            )
        }
    }

    @Test
    fun liveTailBeforeHistoryAndSameContentPositionRepairUseIndependentCursors() {
        ArchiveHttpFixture().use { http ->
            http.reply(
                path,
                json =
                    page(
                        100,
                        8,
                        mapOf(8L to 47L, 9L to 49L),
                        row("new", 8, "user", 1),
                        row("reply", 9, "assistant"),
                    ),
            )
            // Older native messages have HIGHER transfer sequences, and the next
            // opaque identity anchor can increase. Neither is a clock/order key.
            http.reply(
                "$path&before=8",
                json =
                    page(
                        300,
                        203,
                        mapOf(203L to 0L, 204L to 8L),
                        row("old", 203, "user", 999),
                        row("tool", 204, "assistant", 0),
                    ),
            )
            http.reply(
                "$path&after=100",
                json = page(400, 0, mapOf(8L to 47L), row("new", 8, "user", 1)),
            )
            val reader = ConversationArchiveReader()
            reader.read(http.client, listOf("run"), false, "")
            val older = reader.older(http.client)
            assertEquals(
                listOf("old", "tool", "new", "reply"),
                older.messages.map { it.value.getString("id") },
            )
            assertTrue(older.hasOlder)
            val updated = reader.read(http.client, listOf("run"), true, "")
            assertEquals(
                listOf("old", "tool", "new", "reply"),
                updated.messages.map { it.value.getString("id") },
            )
            assertTrue(
                "Cursor-only observations must not change the rendered history",
                ConversationOrdering.samePresentation(older.messages, updated.messages),
            )
            assertEquals(1, http.count("$path&after=100"))
        }
    }

    @Test
    fun nativeContentAndPositionChangesStillInvalidateThePresentation() {
        val first =
            ConversationHistory.Message(
                "run",
                JSONObject("""{"id":"answer","content":[{"type":"text","text":"old"}]}"""),
                7,
                12,
            )
        val original = listOf(first)
        val changed =
            first.copy(
                value = JSONObject("""{"id":"answer","content":[{"type":"text","text":"new"}]}""")
            )
        assertFalse(ConversationOrdering.samePresentation(original, listOf(changed)))
        assertFalse(
            ConversationOrdering.samePresentation(original, listOf(first.copy(position = 13)))
        )
    }

    @Test
    fun aNewTurnsExcerptOffsetsAreNotComparedWithArchivedConversationPositions() {
        ArchiveHttpFixture().use { http ->
            val oldPath = "/v1/commands/old/archive/window?conversation=true"
            val old =
                JSONObject(
                    page(
                        100,
                        0,
                        mapOf(1L to 1000L, 2L to 2000L),
                        row("old-prompt", 1, "user"),
                        row("old-answer", 2, "assistant"),
                    )
                )
            old.getJSONObject("status").put("final_scan_complete", true)
            http.reply(oldPath, json = old.toString())
            http.reply(path, json = page(0, 0, emptyMap()))
            http.replyWithNewTurn()
            val reader = ConversationArchiveReader()
            reader.read(http.client, listOf("old"), false, "")
            val next = reader.read(http.client, listOf("old", "run"), false, "")
            assertEquals(
                listOf("old-prompt", "old-answer", "new-prompt", "new-answer"),
                next.messages.map { it.value.getString("id") },
            )
        }
    }

    @Test
    fun liveNativeSuffixStartsANewTurnEvenWhenItsProjectionHasOnlyLocalArrayOffsets() {
        ArchiveHttpFixture().use { http ->
            val idle = row("old-end", 2, "idle")
            idle.getJSONObject("message").put("outcome", "succeeded")
            http.reply(
                path,
                json =
                    page(
                        100,
                        0,
                        mapOf(1L to 1000L, 2L to 2000L),
                        row("old-prompt", 1, "user"),
                        idle,
                    ),
            )
            http.replyWithNewTurn()
            val reader = ConversationArchiveReader()
            val rows = reader.read(http.client, listOf("run"), false, "run").messages
            assertEquals(
                listOf("old-prompt", "old-end", "new-prompt", "new-answer"),
                rows.map { it.value.getString("id") },
            )
            assertNull(ConversationHistory.currentTurnOutcome(rows, "run"))
        }
    }

    @Test
    fun positionCorrectionReplacesEarlierSlotWithoutReplacingNewerContent() {
        val old =
            ConversationHistory.Message(
                "run",
                JSONObject().put("id", "old").put("text", "latest"),
                99,
                900,
                0,
                100,
            )
        val tail = ConversationHistory.Message("run", JSONObject().put("id", "new"), 1, 47)
        val corrected = ConversationHistory.Message("run", old.value, 99, 0, 0, 200)
        val delayed =
            ConversationHistory.Message(
                "run",
                JSONObject().put("id", "old").put("text", "stale"),
                1,
                900,
                0,
                150,
            )
        val rows =
            ConversationHistory.ordered(
                listOf(listOf(tail, old), listOf(corrected), listOf(delayed))
            )
        assertEquals(listOf("old", "new"), rows.map { it.value.getString("id") })
        assertEquals("latest", rows[0].value.getString("text"))
        assertEquals(0L, rows[0].position)
    }

    @Test
    fun completedArchivesDoNotPollForRetiredOrderRepairs() {
        ArchiveHttpFixture().use { http ->
            val initial = JSONObject(page(100, 0, mapOf(1L to 900L), row("old", 1, "assistant")))
            initial.getJSONObject("status").put("final_scan_complete", true)
            initial.put("order_pending", true)
            val corrected = JSONObject(page(200, 0, mapOf(1L to 0L), row("old", 1, "assistant")))
            corrected.getJSONObject("status").put("final_scan_complete", true)
            http.reply(path, json = initial.toString())
            http.reply("$path&after=100", json = corrected.toString())
            val reader = ConversationArchiveReader()
            reader.read(http.client, listOf("run"), false, "")
            assertTrue(
                "Content completion is not an order-repair status",
                reader.finalScanComplete("run"),
            )
            assertEquals(
                900L,
                reader.read(http.client, listOf("run"), false, "").messages[0].position,
            )
            reader.read(http.client, listOf("run"), false, "")
            assertEquals(1, http.count(path))
            assertEquals(0, http.count("$path&after=100"))
            assertEquals(0, http.count("$path&after=200"))
            assertEquals(0, http.count("/v1/health"))
        }
    }
}
