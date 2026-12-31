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
class NavigationLoadTest {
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

    @Test fun backInterruptsReadWithoutWaitingForDisconnect() = cancelRead(false)

    @Test fun scopeCancellationAlsoInterruptsAnActiveRead() = cancelRead(true)

    private fun cancelRead(cancelScope: Boolean) {
        ArchiveHttpFixture().use { http ->
            val load = NavigationLoad()
            val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
            val opened = CountDownLatch(1)
            val finished = CountDownLatch(1)
            val interrupted = AtomicBoolean()
            val rejected = AtomicBoolean()
            val release = CountDownLatch(1)
            http.respond("/pending") { exchange ->
                if (!cancelScope) {
                    exchange.sendResponseHeaders(200, 0)
                    exchange.responseBody.write('{'.code)
                    exchange.responseBody.flush()
                }
                opened.countDown()
                release.await(10, TimeUnit.SECONDS)
            }
            try {
                load.start(scope) {
                    try {
                        http.client.request("GET", "/pending", null)
                    } catch (_: InterruptedException) {
                        interrupted.set(true)
                        try {
                            http.client.request("GET", "/late", null)
                        } catch (_: InterruptedException) {
                            rejected.set(true)
                        }
                    } finally {
                        finished.countDown()
                    }
                }
                assertTrue(opened.await(5, TimeUnit.SECONDS))
                if (cancelScope) scope.cancel()
                else {
                    load.cancel()
                    load.cancel()
                }
                assertTrue(finished.await(2, TimeUnit.SECONDS))
                assertTrue(interrupted.get())
                assertTrue(rejected.get())
                assertEquals(0, http.count("/late"))
                assertEquals(1, http.count("/pending"))
            } finally {
                release.countDown()
                scope.cancel()
            }
        }
    }

    @Test
    fun cancellingCompletedLoadLeavesSameConnectionReusable() = runTest {
        ArchiveHttpFixture().use { http ->
            val peers = mutableListOf<Int>()
            repeat(2) {
                http.respond("/ok") { exchange ->
                    peers.add(exchange.remoteAddress.port)
                    exchange.sendResponseHeaders(200, 2)
                    exchange.responseBody.write("{}".toByteArray())
                }
            }
            val load = NavigationLoad(StandardTestDispatcher(testScheduler))
            load.start(this) { http.client.request("GET", "/ok", null) }
            runCurrent()
            load.cancel()
            runCurrent()
            http.client.request("GET", "/ok", null)
            assertEquals(2, peers.size)
            assertEquals(peers.first(), peers.last())
        }
    }

    @Test
    fun cancellationScopeDoesNotLeakIntoConcurrentWrites() {
        ArchiveHttpFixture().use { http ->
            val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
            val load = NavigationLoad()
            val opened = CountDownLatch(1)
            val release = CountDownLatch(1)
            http.respond("/read") {
                opened.countDown()
                release.await(10, TimeUnit.SECONDS)
            }
            http.respond("/save") { exchange ->
                load.cancel()
                exchange.sendResponseHeaders(200, 2)
                exchange.responseBody.write("{}".toByteArray())
            }
            try {
                load.start(scope) { runCatching { http.client.request("GET", "/read", null) } }
                assertTrue(opened.await(5, TimeUnit.SECONDS))
                assertEquals("{}", http.client.request("POST", "/save", null).toString())
                assertTrue(load.cancelled())
            } finally {
                release.countDown()
                scope.cancel()
            }
        }
    }
}
