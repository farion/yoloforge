package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class SyncCliPollingTest {
    @Test
    fun incrementalReadResumesAtLastCursorAndCancellationStopsLongPoll() = runTest {
        val reads = mutableListOf<ULong>()
        val received = mutableListOf<SyncCliBatch>()
        val failures = mutableListOf<String>()
        var cancelled = false
        val job = launch {
            SyncCliPolling(
                    read = {
                        reads.add(it)
                        if (reads.size == 1) SyncCliBatch(43u, emptyList(), false)
                        else
                            try {
                                awaitCancellation()
                            } finally {
                                cancelled = true
                            }
                    },
                    receive = { received.add(it) },
                    failed = { failures.add(it) },
                )
                .run(42u)
        }
        runCurrent()
        assertEquals(listOf(42uL, 43uL), reads)
        assertEquals(1, received.size)
        job.cancel()
        runCurrent()
        assertTrue(cancelled)
        assertTrue(failures.isEmpty())
    }

    @Test
    fun connectionFailureRetriesSamePositionAndEmptyReplyDoesNotSpin() = runTest {
        val reads = mutableListOf<ULong>()
        val waits = mutableListOf<Long>()
        val errors = mutableListOf<String>()
        val job = launch {
            SyncCliPolling(
                    read = {
                        reads.add(it)
                        when (reads.size) {
                            1 -> throw Api.HttpFailure(503)
                            2 -> SyncCliBatch(it, emptyList(), false)
                            else -> awaitCancellation()
                        }
                    },
                    receive = {},
                    failed = { errors.add(it) },
                    pause = { waits.add(it) },
                )
                .run(ULong.MAX_VALUE)
        }
        runCurrent()
        job.cancel()
        assertEquals(listOf(ULong.MAX_VALUE, ULong.MAX_VALUE, ULong.MAX_VALUE), reads)
        assertEquals(listOf(3000L, 250L), waits)
        assertEquals(
            listOf("Live-CLI-Abruf fehlgeschlagen: HTTP 503. Neuer Versuch in 3 s."),
            errors,
        )
    }

    @Test
    fun cancellationIsNotPresentedAsTransportFailure() = runTest {
        val errors = mutableListOf<String>()
        val job = launch {
            SyncCliPolling(
                    read = { throw CancellationException() },
                    receive = { fail("Cancelled read published output") },
                    failed = { errors.add(it) },
                )
                .run(0u)
        }
        job.join()
        assertTrue(errors.isEmpty())
    }

    @Test
    fun truncatedResetResumesPollingAtSmallerCursorWithoutRetry() = runTest {
        val reads = mutableListOf<ULong>()
        var feed = SyncCliFeed(cursor = 100u, lines = listOf(SyncCliLine("Runner", "old", 1)))
        val errors = mutableListOf<String>()
        val job = launch {
            SyncCliPolling(
                    read = {
                        reads.add(it)
                        when (reads.size) {
                            1 -> SyncCliBatch(2u, listOf(SyncCliLine("Runner", "reset", 2)), true)
                            2 -> SyncCliBatch(3u, listOf(SyncCliLine("Runner", "new", 3)), false)
                            else -> awaitCancellation()
                        }
                    },
                    receive = { feed = feed.append(it) },
                    failed = { errors.add(it) },
                )
                .run(feed.cursor)
        }
        runCurrent()
        job.cancel()
        assertEquals(listOf(100uL, 2uL, 3uL), reads)
        assertEquals(listOf("reset", "new"), feed.lines.map { it.text })
        assertEquals(3uL, feed.cursor)
        assertTrue(feed.truncated)
        assertTrue(errors.isEmpty())
    }
}
