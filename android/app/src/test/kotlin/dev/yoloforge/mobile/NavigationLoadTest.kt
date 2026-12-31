package dev.yoloforge.mobile

import java.net.HttpURLConnection
import java.net.URL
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
class NavigationLoadTest {
    private class Connection : HttpURLConnection(URL("http://localhost/")) {
        @Volatile var disconnected = false

        override fun disconnect() {
            disconnected = true
        }

        override fun usingProxy() = false

        override fun connect() {}
    }

    @Test
    fun delayedResponseCannotRenderAfterSelectionChanged() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val old = NavigationLoad(io)
        val current = NavigationLoad(io)
        val replies = ArrayList<() -> Unit>()
        val rendered = ArrayList<String>()
        old.start(this, { replies.add(NavigationLoad.delivery { rendered.add("old") }) })
        runCurrent()
        old.cancel()
        current.start(this, { replies.add(NavigationLoad.delivery { rendered.add("current") }) })
        runCurrent()
        replies[1]()
        replies[0]()
        assertEquals(listOf("current"), rendered)
    }

    @Test
    fun navigationCancellationDoesNotDropActionDelivery() {
        val rendered = ArrayList<String>()
        val action = NavigationLoad.delivery { rendered.add("saved") }
        NavigationLoad().cancel()
        action()
        assertEquals(listOf("saved"), rendered)
    }

    @Test
    fun cancelledQueuedReadNeverStarts() = runTest {
        val load = NavigationLoad(StandardTestDispatcher(testScheduler))
        var ran = false
        load.start(this, { ran = true })
        load.cancel()
        runCurrent()
        assertTrue(load.cancelled())
        assertFalse(ran)
    }

    @Test
    fun cancellationBeforeStartDoesNotQueueRead() = runTest {
        val load = NavigationLoad(StandardTestDispatcher(testScheduler))
        load.cancel()
        load.start(this, { fail("Cancelled read started") })
        runCurrent()
        assertTrue(load.cancelled())
    }

    @Test
    fun backInterruptsReadWithoutWaitingForDisconnect() {
        val load = NavigationLoad()
        val connection = Connection()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val opened = CountDownLatch(1)
        val finished = CountDownLatch(1)
        val interrupted = AtomicBoolean()
        val rejected = AtomicBoolean()
        try {
            load.start(
                scope,
                {
                    try {
                        NavigationLoad.opened(connection)
                        opened.countDown()
                        CountDownLatch(1).await()
                    } catch (_: InterruptedException) {
                        interrupted.set(true)
                        try {
                            NavigationLoad.opened(connection)
                        } catch (_: InterruptedException) {
                            rejected.set(true)
                        }
                    } finally {
                        finished.countDown()
                    }
                },
            )
            assertTrue(opened.await(2, TimeUnit.SECONDS))
            load.cancel()
            assertTrue(finished.await(2, TimeUnit.SECONDS))
            assertTrue(interrupted.get())
            assertTrue(rejected.get())
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun completedConnectionIsNotDisconnectedAgain() = runTest {
        val load = NavigationLoad(StandardTestDispatcher(testScheduler))
        val connection = Connection()
        load.start(
            this,
            {
                NavigationLoad.opened(connection)
                NavigationLoad.closed(connection)
            },
        )
        runCurrent()
        load.cancel()
        runCurrent()
        assertFalse(connection.disconnected)
    }

    @Test
    fun connectionCleanupIsQueuedOffTheCancellingCallerAndRunsOnlyOnce() = runTest {
        val load = NavigationLoad(StandardTestDispatcher(testScheduler))
        val connection = Connection()
        load.start(this, { NavigationLoad.opened(connection) })
        runCurrent()
        load.cancel()
        load.cancel()
        assertFalse(connection.disconnected)
        runCurrent()
        assertTrue(connection.disconnected)
    }

    @Test
    fun cancellationScopeDoesNotLeakIntoOtherRequests() = runTest {
        val load = NavigationLoad(StandardTestDispatcher(testScheduler))
        load.start(this, {})
        runCurrent()
        load.cancel()
        val unrelated = Connection()
        NavigationLoad.opened(unrelated)
        NavigationLoad.closed(unrelated)
        assertFalse(unrelated.disconnected)
    }

    @Test
    fun scopeCancellationAlsoInterruptsAnActiveRead() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val opened = CountDownLatch(1)
        val finished = CountDownLatch(1)
        NavigationLoad()
            .start(
                scope,
                {
                    try {
                        opened.countDown()
                        CountDownLatch(1).await()
                    } catch (_: InterruptedException) {
                        finished.countDown()
                    }
                },
            )
        try {
            assertTrue(opened.await(2, TimeUnit.SECONDS))
            scope.cancel()
            assertTrue(finished.await(2, TimeUnit.SECONDS))
        } finally {
            scope.cancel()
        }
    }
}
