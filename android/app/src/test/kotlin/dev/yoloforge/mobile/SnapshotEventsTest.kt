package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SnapshotEventsTest {
    private val http = ArchiveHttpFixture()
    private val path = "/v1/desktop/events/stream"
    private val clock = TestCoroutineScheduler()
    private val dispatcher = StandardTestDispatcher(clock)
    private var changes = 0
    private val statistics = mutableListOf<String>()

    @After fun stop() = http.close()

    // Real socket completions post continuations to this dispatcher. Only advance reconnect
    // time explicitly, never while waiting for the OS to deliver a frame.
    private fun await(ready: () -> Boolean) = runBlocking {
        withTimeout(5000) {
            do {
                clock.runCurrent()
                if (ready()) break
                delay(2)
            } while (true)
        }
    }

    private fun reply(vararg frames: String) {
        http.reply(
            path,
            json = frames.joinToString("") { "data: $it\r\n\r\n" },
            contentType = "text/event-stream",
        )
    }

    private fun listen() =
        SnapshotEvents(
            http.client,
            5,
            { changes++ },
            { statistics.add(it) },
            dispatcher = dispatcher,
        )

    @Test
    fun liveReviewSurvivesOlderViewResponsesUntilRework() {
        val statuses =
            listOf(
                "in_progress",
                "implementation_saving",
                "handoff_pending",
                "validation_queued",
                "validation_starting",
                "validating",
                "validating",
                "validation_finalizing",
                "rework_queued",
                "in_progress",
            )
        val frames =
            statuses.mapIndexed { index, status ->
                val sequence = index + 6
                """{"sequence":$sequence,"kind":"ticket.updated","aggregate_id":"t","payload":{"intent":{"id":"t","revision":$sequence,"status":"$status"}}}"""
            }
        reply(*frames.toTypedArray())
        fun stale() =
            ApiView(
                JSONObject(
                    """{"snapshot":{"boot_id":"b"},"rows":[{"id":"t","revision":1,"status":"handoff_pending"}]}"""
                ),
                JSONObject(),
            )
        val view = stale()
        val received = mutableListOf<String>()
        SnapshotEvents(
                http.client,
                5,
                {},
                intentChanged = { row ->
                    view.observeIntent(row)
                    val delayed = stale()
                    delayed.retainNewerIntents(view)
                    received.add(IntentFlow.state(delayed.intents().single()).code)
                },
                dispatcher = dispatcher,
            )
            .use { events ->
                await { events.cursor() == 5L + statuses.size && !events.connected() }
                assertEquals(statuses, received)
            }
    }

    @Test
    fun releaseFramesDeliverStatusBeforeAnySnapshotOrNavigation() {
        reply(
            """{"sequence":6,"kind":"release.started","aggregate_id":"run","payload":{"release":{"id":"run","status":"running"}}}""",
            """{"sequence":7,"kind":"release.finished","aggregate_id":"run","payload":{"release":{"id":"run","status":"succeeded"}}}""",
        )
        val received = mutableListOf<String>()
        SnapshotEvents(
                http.client,
                5,
                {},
                releaseChanged = { received.add(it.getString("status")) },
                dispatcher = dispatcher,
            )
            .use { events ->
                await { events.cursor() == 7L && !events.connected() }
                assertEquals(listOf("running", "succeeded"), received)
            }
    }

    @Test
    fun archiveFramesDeliverTheirContentWithoutSnapshotInvalidationOrATimer() {
        reply(
            """{"sequence":6,"kind":"archive.updated","aggregate_id":"run","payload":{"archive":{"entries":[{"text":"H"}]}}}""",
            """{"sequence":7,"kind":"archive.updated","aggregate_id":"run","payload":{"archive":{"entries":[{"text":"Ha"}]}}}""",
        )
        val received = mutableListOf<String>()
        SnapshotEvents(
                http.client,
                5,
                { changes++ },
                archiveChanged = { id, archive ->
                    received.add(
                        id +
                            ":" +
                            archive.getJSONArray("entries").getJSONObject(0).getString("text")
                    )
                },
                dispatcher = dispatcher,
            )
            .use { events ->
                await { events.cursor() == 7L && !events.connected() }
                assertEquals(listOf("run:H", "run:Ha"), received)
                assertEquals(0, changes)
            }
    }

    @Test
    fun completedSubagentArchivesInvalidateTheConversationWithoutASeparatePollingTimer() {
        val frame = """{"sequence":6,"kind":"archive.subagents","aggregate_id":"command"}"""
        reply(frame, frame)
        listen().use { events -> await { events.cursor() == 6L && !events.connected() } }
        clock.advanceTimeBy(60000)
        assertEquals(1, changes)
        assertTrue(statistics.isEmpty())
        assertEquals(1, http.count(path))
    }

    @Test
    fun statisticsEventsOnlyInvalidateTheirDialogAndReconnectInvalidatesBoth() {
        repeat(2) {
            reply(
                """{"sequence":6,"kind":"statistics.updated","aggregate_id":"chat"}""",
                """{"sequence":7,"kind":"project.updated"}""",
            )
        }
        listen().use { events ->
            await { events.cursor() == 7L && !events.connected() }
            assertEquals(1, changes)
            assertEquals(listOf("chat"), statistics)
            clock.advanceTimeBy(1000)
            await { changes == 2 && !events.connected() }
        }
        clock.advanceTimeBy(60000)
        assertEquals(2, changes)
        assertEquals(listOf("chat", ""), statistics)
    }

    @Test
    fun reconnectResumesFromLatestCursorAndInvalidatesOnlyAfterARealConnection() {
        repeat(2) { reply("""{"sequence":6}""", """{"sequence":4}""") }
        val events = listen()
        events.use {
            await { events.cursor() == 6L && !events.connected() }
            assertEquals(1, changes)
            assertEquals(
                "Bearer fixture",
                http.requests(path).single().headers.getFirst("Authorization"),
            )
            clock.advanceTimeBy(1000)
            await { changes == 2 && !events.connected() }
            assertEquals(
                listOf("5", "6"),
                http.requests(path).map { it.headers.getFirst("Last-Event-ID") },
            )
        }
        clock.advanceTimeBy(60000)
        assertEquals(2, http.count(path))
        assertEquals(2, changes)
        assertFalse(events.connected())
    }

    @Test
    fun reconnectAfterBrokenFrameAndTransientErrorUsesOnlyCompletedJsonSequence() {
        http.reply(
            path,
            json = "id: 900\ndata: {\"sequence\":6}\n\nid: 901\ndata: {\"sequence\":7\n\n",
            contentType = "text/event-stream",
        )
        http.reply(path, 503, "{}")
        reply(
            """{"sequence":6}""",
            """{"sequence":7,"kind":"statistics.updated","aggregate_id":"chat"}""",
        )
        listen().use { events ->
            await { events.cursor() == 6L && !events.connected() }
            clock.advanceTimeBy(1000)
            await { http.count(path) == 2 }
            await {
                clock.advanceTimeBy(100)
                events.cursor() == 7L
            }
            assertEquals(
                listOf("5", "6", "6"),
                http.requests(path).map { it.headers.getFirst("Last-Event-ID") },
            )
            assertEquals(listOf("", "chat"), statistics)
            assertEquals(2, changes)
        }
    }

    @Test
    fun requestCancellationRetriesWhileOwnerIsActive() {
        val cursors = mutableListOf<Long>()
        val stream = SnapshotEventStream(5, {}, {}, {}, { _, _ -> }, {})
        val job =
            CoroutineScope(dispatcher).launch {
                stream.listen { cursor, _ ->
                    cursors.add(cursor)
                    if (cursors.size == 1) throw CancellationException("request ended")
                    false
                }
            }
        clock.advanceUntilIdle()
        assertEquals(listOf(5L, 5L), cursors)
        assertTrue(job.isCompleted)
        assertFalse(job.isCancelled)
    }

    @Test
    fun unsupportedOptionalStreamDoesNotRetryOrBlockOtherWork() {
        for (status in listOf(401, 403, 404, 405)) {
            http.reply(path, status, "{}")
            listen().use { events ->
                await { events.listener.isCompleted }
                clock.advanceTimeBy(60000)
                assertFalse(events.connected())
                assertEquals(5L, events.cursor())
                assertEquals(0, changes)
            }
        }
        assertEquals(4, http.count(path))
    }

    @Test
    fun closeBeforeStartNeverOpensNetwork() {
        val events = SnapshotEvents(http.client, 7, { changes++ }, dispatcher = dispatcher)
        events.close()
        clock.runCurrent()
        assertEquals(7L, events.cursor())
        assertEquals(0, http.count(path))
        assertEquals(0, changes)
    }

    @Test
    fun closingActiveStreamStopsSocketAndLeavesOtherCallsUsable() {
        val disconnected = java.util.concurrent.CountDownLatch(1)
        http.respond(path) { exchange ->
            exchange.sendResponseHeaders(200, 0)
            val output = exchange.responseBody
            output.write("data: {\"sequence\":6}\n\n".toByteArray())
            try {
                while (true) {
                    output.write(": tick\n\n".toByteArray())
                    output.flush()
                    Thread.sleep(10)
                }
            } catch (_: java.io.IOException) {
                disconnected.countDown()
            }
        }
        val events = listen()
        events.use { await { events.cursor() == 6L && events.connected() } }
        await { events.listener.isCompleted }
        assertTrue(disconnected.await(2, java.util.concurrent.TimeUnit.SECONDS))
        assertFalse(events.connected())
        assertEquals(1, changes)
        http.reply("/v1/health", json = "{}")
        assertEquals(200, http.client.healthStatus())
    }
}
