package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConnectionDetailsSourceTest {
    @Test
    fun localPendingRecordBelongsOnlyToItsOriginalServer() {
        var pending: JSONObject? = JSONObject().put("base", "https://first.example")
        val source =
            LegacyConnectionDetailsSource("https://first.example", { pending }, { "operator" })
        assertEquals(1, source.read().pendingCount)
        pending = JSONObject().put("base", "https://other.example")
        assertEquals(0, source.read().pendingCount)
        pending = null
        assertEquals(0, source.read().pendingCount)
    }

    @Test
    fun roleUpdatesAreBackgroundBoundedButDoNotStayStaleForEntireSession() {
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
        assertEquals("operator", source.read().role)
        role = "viewer"
        now += 59_999
        assertEquals("operator", source.read().role)
        assertEquals(1, requests)
        now++
        assertEquals("viewer", source.read().role)
        assertEquals(2, requests)
    }

    @Test
    fun unavailableVaultAndOptionalRoleDoNotPreventBackgroundObservation() {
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
        repeat(3) { assertEquals(ConnectionDetails(null, null), source.read()) }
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
        assertThrows(CancellationException::class.java) { source.read() }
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
        try {
            assertThrows(InterruptedException::class.java) { source.read() }
            assertTrue(Thread.currentThread().isInterrupted)
        } finally {
            Thread.interrupted()
        }
    }
}
