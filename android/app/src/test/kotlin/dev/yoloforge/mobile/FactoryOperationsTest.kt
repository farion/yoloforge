package dev.yoloforge.mobile

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class FactoryOperationsTest {
    @Test
    fun acceptedOperationsAreFifoAndFailuresDoNotStopTheNextMutation() = runTest {
        val queue = SerialOperations(backgroundScope)
        val gate = CompletableDeferred<Unit>()
        val events = ArrayList<String>()
        queue.submit({ fail(it.message) }) {
            events.add("first-start")
            gate.await()
            events.add("first-end")
        }
        queue.submit({ events.add("rejected") }) {
            events.add("second")
            throw IllegalStateException("rejected")
        }
        queue.submit({ fail(it.message) }) { events.add("third") }
        runCurrent()
        assertEquals(listOf("first-start"), events)
        gate.complete(Unit)
        runCurrent()
        assertEquals(listOf("first-start", "first-end", "second", "rejected", "third"), events)
    }

    @Test
    fun cancellingAnUnrelatedUiScopeDoesNotCancelAnAcceptedMutation() = runTest {
        val ui = CoroutineScope(SupervisorJob() + StandardTestDispatcher(testScheduler))
        val queue = SerialOperations(backgroundScope)
        var saved = false
        queue.submit({ fail(it.message) }) { saved = true }
        ui.cancel()
        runCurrent()
        assertTrue(saved)
    }

    @Test
    fun aStoppedConsumerRejectsNewWorkAndReportsUndispatchedWorkPrecisely() = runTest {
        val owner = CoroutineScope(SupervisorJob() + StandardTestDispatcher(testScheduler))
        val queue = SerialOperations(owner)
        val failures = ArrayList<Throwable>()
        queue.submit({ failures.add(it) }) { fail("Must not start") }
        owner.cancel()
        runCurrent()
        assertEquals(1, failures.size)
        assertTrue(failures.single() is OperationNotStarted)
        assertFalse(queue.submit({ fail("Not queued") }) { fail("Not started") })
    }
}
