package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class ChatListOrderingTest {
    private fun chat(id: String, created: Long, state: String = "open") =
        JSONObject().put("id", id).put("created_unix_ms", created).put("state", state)

    private fun ids(rows: List<JSONObject>) = rows.map { it.getString("id") }

    @Test
    fun newestCreatedChatFirstRegardlessOfActivityOrInputOrder() {
        val old =
            chat("ffffffff-ffff-ffff-ffff-ffffffffffff", 10)
                .put("updated_unix_ms", 1000)
                .put("current_command_id", "newest-run")
        val newest = chat("00000000-0000-0000-0000-000000000001", 30)
        val middle = chat("80000000-0000-0000-0000-000000000000", 20)
        val expected = ids(listOf(newest, middle, old))
        for (input in listOf(listOf(old, newest, middle), listOf(middle, old, newest))) {
            assertEquals(expected, ids(ChatListOrdering.ordered(input)))
        }
    }

    @Test
    fun equalTimestampsUseDescendingUuidForOpenAndArchivedChats() {
        // UUIDs compare by unsigned bytes on desktop, not Java UUID's signed longs.
        val identifiers =
            listOf(
                "00000000-0000-0000-0000-000000000001",
                "7fffffff-ffff-ffff-ffff-ffffffffffff",
                "80000000-0000-0000-0000-000000000000",
                "ffffffff-ffff-ffff-ffff-ffffffffffff",
            )
        for (state in listOf("open", "archived")) {
            val rows = identifiers.map { chat(it, 42, state) }
            for (shift in rows.indices) {
                val shuffled = rows.drop(shift) + rows.take(shift)
                assertEquals(identifiers.reversed(), ids(ChatListOrdering.ordered(shuffled)))
            }
        }
    }

    @Test
    fun sortingDoesNotMutateSnapshotAndHandlesEmptyLists() {
        val rows = listOf(chat("a", 1), chat("b", 2))
        ChatListOrdering.ordered(rows)
        assertEquals(listOf("a", "b"), ids(rows))
        assertEquals(emptyList<String>(), ids(ChatListOrdering.ordered(emptyList())))
    }
}
