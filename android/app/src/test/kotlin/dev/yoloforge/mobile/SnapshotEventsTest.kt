package dev.yoloforge.mobile

import java.io.ByteArrayInputStream
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SnapshotEventsTest {
    @Test
    fun releaseFramesDeliverStatusBeforeAnySnapshotOrNavigation() = runTest {
        val received = mutableListOf<String>()
        val events =
            SnapshotEvents(
                5,
                {},
                {
                    Connection(
                        text =
                            "data: {\"sequence\":6,\"kind\":\"release.started\",\"aggregate_id\":\"run\"," +
                                "\"payload\":{\"release\":{\"id\":\"run\",\"status\":\"running\"}}}\n\n" +
                                "data: {\"sequence\":7,\"kind\":\"release.finished\",\"aggregate_id\":\"run\"," +
                                "\"payload\":{\"release\":{\"id\":\"run\",\"status\":\"succeeded\"}}}\n\n"
                    )
                },
                StandardTestDispatcher(testScheduler),
                releaseChanged = { received.add(it.getString("status")) },
            )
        try {
            runCurrent()
            assertEquals(listOf("running", "succeeded"), received)
            assertEquals(7L, events.cursor())
        } finally {
            events.close()
        }
    }

    @Test
    fun archiveFramesDeliverTheirContentWithoutSnapshotInvalidationOrATimer() = runTest {
        var changes = 0
        val received = mutableListOf<String>()
        val events =
            SnapshotEvents(
                5,
                { changes++ },
                {
                    Connection(
                        text =
                            "data: {\"sequence\":6,\"kind\":\"archive.updated\",\"aggregate_id\":\"run\"," +
                                "\"payload\":{\"archive\":{\"entries\":[{\"text\":\"H\"}]}}}\n\n" +
                                "data: {\"sequence\":7,\"kind\":\"archive.updated\",\"aggregate_id\":\"run\"," +
                                "\"payload\":{\"archive\":{\"entries\":[{\"text\":\"Ha\"}]}}}\n\n"
                    )
                },
                StandardTestDispatcher(testScheduler),
                archiveChanged = { id, archive ->
                    assertEquals("run", id)
                    received.add(archive.getJSONArray("entries").getJSONObject(0).getString("text"))
                },
            )
        try {
            runCurrent()
            assertEquals(listOf("H", "Ha"), received)
            assertEquals(0, changes)
            assertEquals(7L, events.cursor())
        } finally {
            events.close()
        }
    }

    @Test
    fun completedSubagentArchivesInvalidateTheConversationWithoutASeparatePollingTimer() = runTest {
        var changes = 0
        val statistics = mutableListOf<String>()
        val events =
            SnapshotEvents(
                5,
                { changes++ },
                {
                    Connection(
                        text =
                            "data: {\"sequence\":6,\"kind\":\"archive.subagents\",\"aggregate_id\":\"command\"}\n\n" +
                                "data: {\"sequence\":6,\"kind\":\"archive.subagents\",\"aggregate_id\":\"command\"}\n\n"
                    )
                },
                StandardTestDispatcher(testScheduler),
                { statistics.add(it) },
            )
        try {
            runCurrent()
            assertEquals(1, changes)
            assertEquals(6L, events.cursor())
            assertTrue(statistics.isEmpty())
            events.close()
            advanceTimeBy(60_000)
            runCurrent()
            assertEquals(1, changes)
        } finally {
            events.close()
        }
    }

    @Test
    fun statisticsEventsOnlyInvalidateTheirDialogAndReconnectInvalidatesBoth() = runTest {
        var changes = 0
        val statistics = mutableListOf<String>()
        val events =
            SnapshotEvents(
                5,
                { changes++ },
                {
                    Connection(
                        text =
                            "data: {\"sequence\":6,\"kind\":\"statistics.updated\",\"aggregate_id\":\"chat\"}\n\n" +
                                "data: {\"sequence\":7,\"kind\":\"project.updated\"}\n\n"
                    )
                },
                StandardTestDispatcher(testScheduler),
                { statistics.add(it) },
            )
        try {
            runCurrent()
            assertEquals(7L, events.cursor())
            assertEquals(1, changes)
            assertEquals(listOf("chat"), statistics)
            advanceTimeBy(1_000)
            runCurrent()
            assertEquals(2, changes)
            assertEquals(listOf("chat", ""), statistics)
            events.close()
            advanceTimeBy(60_000)
            runCurrent()
            assertEquals(listOf("chat", ""), statistics)
        } finally {
            events.close()
        }
    }

    private class Connection(private val status: Int = 200, text: String = "") :
        HttpURLConnection(URL("https://factory.example/events")) {
        private val bytes = text.toByteArray()
        var disconnected = false

        override fun getResponseCode(): Int = status

        override fun getInputStream() = ByteArrayInputStream(bytes)

        override fun connect() = Unit

        override fun usingProxy() = false

        override fun disconnect() {
            disconnected = true
        }
    }

    @Test
    fun reconnectResumesFromLatestCursorAndInvalidatesOnlyAfterARealConnection() = runTest {
        val connections = mutableListOf<Connection>()
        var changes = 0
        val events =
            SnapshotEvents(
                5,
                { changes++ },
                {
                    Connection(text = "data: {\"sequence\":6}\n\ndata: {\"sequence\":4}\n\n")
                        .also(connections::add)
                },
                StandardTestDispatcher(testScheduler),
            )
        try {
            runCurrent()
            assertEquals(6L, events.cursor())
            assertEquals(1, changes)
            assertEquals("5", connections[0].getRequestProperty("Last-Event-ID"))
            assertTrue(connections[0].disconnected)
            advanceTimeBy(1_000)
            runCurrent()
            assertEquals(2, connections.size)
            assertEquals("6", connections[1].getRequestProperty("Last-Event-ID"))
            assertEquals(2, changes) // Reconnect invalidates; duplicate/older events do not.
            events.close()
            advanceTimeBy(60_000)
            runCurrent()
            assertEquals(2, connections.size)
            assertFalse(events.connected())
        } finally {
            events.close()
        }
    }

    @Test
    fun unsupportedOptionalStreamDoesNotRetryOrBlockOtherWork() = runTest {
        for (status in listOf(401, 403, 404, 405)) {
            var requests = 0
            val events =
                SnapshotEvents(
                    1,
                    { fail("Rejected stream must not invalidate") },
                    {
                        requests++
                        Connection(status)
                    },
                    StandardTestDispatcher(testScheduler),
                )
            try {
                runCurrent()
                advanceTimeBy(60_000)
                runCurrent()
                assertEquals(1, requests)
                assertEquals(1L, events.cursor())
                assertFalse(events.connected())
            } finally {
                events.close()
            }
        }
    }

    @Test
    fun closeBeforeStartNeverOpensNetwork() = runTest {
        val events =
            SnapshotEvents(
                7,
                { fail("Closed stream delivered") },
                { error("Closed stream opened network") },
                StandardTestDispatcher(testScheduler),
            )
        events.close()
        runCurrent()
        assertEquals(7L, events.cursor())
    }
}
