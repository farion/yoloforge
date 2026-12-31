package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class UnusedChatTest {
    private fun empty() = JSONObject("""{"id":"chat","state":"open"}""")

    @Test
    fun onlyUntouchedChatsAreDiscarded() {
        assertTrue(UnusedChat.discard(empty(), "", 0, 0))
        assertFalse(UnusedChat.discard(empty(), " ", 0, 0))
        assertFalse(UnusedChat.discard(empty(), "", 1, 0))
        assertFalse(UnusedChat.discard(empty(), "", 0, 1))
        assertFalse(UnusedChat.unused(null))
        for (field in
            listOf(
                "selection",
                "stream_id",
                "root_command_id",
                "current_command_id",
                "queue_wait",
            )) {
            assertFalse(field, UnusedChat.unused(empty().put(field, "work")))
        }
        for (field in listOf("release_agent", "decision_pending", "preparation_failed")) {
            assertFalse(field, UnusedChat.unused(empty().put(field, true)))
        }
        for (state in listOf("archiving", "archived")) {
            assertFalse(UnusedChat.unused(empty().put("state", state)))
        }
    }

    @Test
    fun deletionReceiptReleasesOnlyDeletedChats() {
        assertTrue(UnusedChat.deleted(empty(), false))
        assertTrue(UnusedChat.deleted(empty(), true))
        val receivedWork = empty().put("current_command_id", "work")
        assertFalse(UnusedChat.deleted(receivedWork, true))
        assertTrue(UnusedChat.deleted(receivedWork, false))
    }
}
