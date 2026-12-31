package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConnectionDetailsSourceTest {
    @Test
    fun localPendingRecordBelongsOnlyToItsOriginalServer() = runBlocking {
        var pending: JSONObject? = JSONObject().put("base", "https://first.example")
        val source =
            LegacyConnectionDetailsSource("https://first.example", { pending }, { "operator" })
        assertEquals(1, source.load().pendingCount)
        pending = JSONObject().put("base", "https://other.example")
        assertEquals(0, source.load().pendingCount)
        pending = null
        assertEquals(0, source.load().pendingCount)
    }

    @Test
    fun roleUpdatesAreBackgroundBoundedButDoNotStayStaleForEntireSession() = runBlocking {
        var now = -100L
        var requests = 0
        var role = "operator"
        val source =
            LegacyConnectionDetailsSource(
                "https://factory.example",
                { null },
                {
                    requests++
                    role
                },
                { now },
            )
        assertEquals("operator", source.load().role)
        role = "viewer"
        now += 59_999
        assertEquals("operator", source.load().role)
        assertEquals(1, requests)
        now++
        assertEquals("viewer", source.load().role)
        assertEquals(2, requests)
    }

    @Test
    fun unavailableVaultAndOptionalRoleDoNotPreventBackgroundObservation() = runBlocking {
        var roleRequests = 0
        val source =
            LegacyConnectionDetailsSource(
                "https://factory.example",
                { throw IllegalStateException("local read failed") },
                {
                    roleRequests++
                    throw java.io.IOException("offline")
                },
                { 0 },
            )
        repeat(3) { assertEquals(ConnectionDetails(null, null), source.load()) }
        assertEquals(1, roleRequests)
    }

    @Test
    fun cancellationIsNeverConvertedIntoMissingOptionalData() {
        val source =
            LegacyConnectionDetailsSource(
                "https://factory.example",
                { throw CancellationException("stopped") },
                {
                    fail("Role must not be read after cancellation")
                    ""
                },
            )
        assertThrows(CancellationException::class.java) { runBlocking { source.load() } }
    }

    @Test
    fun interruptionStopsBeforeStartingOptionalNetworkRequest() {
        val source =
            LegacyConnectionDetailsSource(
                "https://factory.example",
                { throw InterruptedException("stopped") },
                {
                    fail("Role must not be read after interruption")
                    ""
                },
            )
        assertThrows(CancellationException::class.java) { runBlocking { source.load() } }
    }

    @Test
    fun cancelledRoleResponseCannotPopulateCacheOrDelayNextRead() = runBlocking {
        lateinit var refresh: Job
        var requests = 0
        val source =
            LegacyConnectionDetailsSource(
                "https://factory.example",
                { null },
                {
                    if (++requests == 1) {
                        refresh.cancel()
                        "operator"
                    } else "viewer"
                },
                { 0 },
            )
        refresh = launch { source.load() }
        refresh.join()
        assertTrue(refresh.isCancelled)
        assertEquals("viewer", source.load().role)
        assertEquals(2, requests)
    }
}
