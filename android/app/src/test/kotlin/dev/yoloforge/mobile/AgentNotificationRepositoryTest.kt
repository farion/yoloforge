package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class AgentNotificationRepositoryTest {
    private fun store() = MemoryRecords().apply {
        put("credentials", JSONObject().put("base", "https://factory.example").put("token", "fixture"))
    }

    @Test
    fun noCredentialsStopsServiceWithoutStartingNetwork() {
        assertSame(
            AgentNotificationState.Stop,
            AgentNotificationRepository(MemoryRecords()) { _, _ -> error("No request expected") }.read(),
        )
    }

    @Test
    fun freshCountIsNotReusedAfterConnectionFailure() {
        var online = true
        val repository = AgentNotificationRepository(store()) { base, token ->
            assertEquals("https://factory.example", base)
            assertEquals("fixture", token)
            if (!online) throw java.io.IOException("offline")
            2L
        }
        assertEquals("2 Agenten laufen", repository.read().caption)
        online = false
        assertSame(AgentNotificationState.Unreachable, repository.read())
    }

    @Test
    fun revokedCredentialsStopOptionalNotificationButNeverModifyOutboxOrDrafts() {
        val store = store().apply {
            put("pending", JSONObject().put("request_id", "once"))
            put("draft", JSONObject().put("prompt", "keep"))
        }
        val before = store.records.toMap()
        for (status in listOf(401, 403)) {
            assertSame(
                AgentNotificationState.Stop,
                AgentNotificationRepository(store) { _, _ -> throw Api.HttpFailure(status) }.read(),
            )
        }
        assertEquals(before, store.records)
    }

    @Test
    fun coroutineCancellationIsNotConvertedIntoAnOfflineStatus() {
        val repository = AgentNotificationRepository(store()) { _, _ -> throw CancellationException("stopped") }
        assertThrows(CancellationException::class.java) { repository.read() }
    }
}
