package dev.yoloforge.mobile

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ConversationReadScopeTest {
    @Test
    fun closeBeforeDispatchNeverStartsQueuedRead() = runTest {
        val parent = CoroutineScope(SupervisorJob())
        val reads = ConversationReadScope(parent, StandardTestDispatcher(testScheduler))
        try {
            reads.submit { fail("Closed conversation started read") }
            reads.close()
            runCurrent()
        } finally {
            parent.cancel()
        }
    }

    @Test
    fun activityLifecycleCancellationAlsoCancelsConversationReadLane() = runTest {
        val parent = CoroutineScope(SupervisorJob())
        val reads = ConversationReadScope(parent, StandardTestDispatcher(testScheduler))
        reads.submit { fail("Destroyed Activity started read") }
        parent.cancel()
        runCurrent()
        reads.close()
    }

    @Test
    fun closingConversationInterruptsItsReadAndDoesNotRunQueuedRead() {
        val parent = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val reads = ConversationReadScope(parent)
        val started = CountDownLatch(1)
        val stopped = CountDownLatch(1)
        val queued = AtomicBoolean()
        try {
            reads.submit {
                started.countDown()
                try {
                    CountDownLatch(1).await()
                } catch (_: InterruptedException) {
                    stopped.countDown()
                }
            }
            assertTrue(started.await(2, TimeUnit.SECONDS))
            reads.submit { queued.set(true) }
            val navigation = CountDownLatch(1)
            reads.navigation { navigation.countDown() }
            assertTrue(navigation.await(2, TimeUnit.SECONDS))
            reads.close()
            assertTrue(stopped.await(2, TimeUnit.SECONDS))
            assertFalse(queued.get())
            assertTrue(parent.coroutineContext[kotlinx.coroutines.Job]!!.isActive)
        } finally {
            reads.close()
            parent.cancel()
        }
    }
}
