package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ActivitySnapshotRefreshTest {
    private class Queue : ActivitySnapshotRefresh.Scheduler {
        val delayed = LinkedHashMap<Runnable, Long>()
        val deliveries = ArrayList<() -> Unit>()

        override fun ui(action: () -> Unit) {
            deliveries.add(action)
        }

        override fun delayed(action: Runnable, delay: Long) {
            delayed[action] = delay
        }

        override fun remove(action: Runnable) {
            delayed.remove(action)
        }

        fun run() {
            val action = delayed.keys.first()
            delayed.remove(action)
            action.run()
        }

        fun deliver() {
            val pending = deliveries.toList()
            deliveries.clear()
            pending.forEach { it() }
        }
    }

    private class Host : ActivitySnapshotRefresh.Host {
        var data: JSONObject? = JSONObject().put("event_cursor", 7).put("boot_id", "boot")
        var state = SnapshotRefreshView(true, true, false, false, false, "Overview")
        var boards = 0
        var live = 0

        override fun snapshot() = data

        override fun view() = state

        override fun api(): Api = throw AssertionError("Tests must not open a client")

        override fun liveSnapshot() {
            live++
        }

        override fun refresh() {
            boards++
        }
    }

    private class Connection(val changed: () -> Unit) : ActivitySnapshotRefresh.Stream {
        var closed = false
        var online = true

        override fun connected() = online && !closed

        override fun close() {
            closed = true
        }
    }

    private class Fixture {
        val queue = Queue()
        val host = Host()
        val opened = ArrayList<Pair<Long, Connection>>()
        val controller =
            ActivitySnapshotRefresh(queue, host) { cursor, changed ->
                Connection(changed).also { opened.add(cursor to it) }
            }
    }

    @Test
    fun constructionAndViewProjectionDoNotOpenStreamsOrReadStatus() {
        val f = Fixture()
        repeat(3) {
            f.controller.connected()
            f.controller.dirty
            f.host.view()
        }
        assertTrue(f.opened.isEmpty())
        assertTrue(f.queue.delayed.isEmpty())
        assertEquals(0, f.host.boards)
    }

    @Test
    fun streamRequiresForegroundAndAnAvailableSnapshotCursor() {
        val f = Fixture()
        f.host.state = f.host.state.copy(foreground = false)
        f.controller.start(true)
        f.host.state = f.host.state.copy(foreground = true)
        f.host.data = null
        f.controller.start(true)
        f.host.data = JSONObject()
        f.controller.start(true)
        assertTrue(f.opened.isEmpty())
        assertTrue(f.queue.delayed.isEmpty())
    }

    @Test
    fun eventBurstsCoalesceIntoOneBackgroundBoardReconciliation() {
        val f = Fixture()
        f.controller.start(true)
        f.controller.start(true)
        repeat(5) { f.controller.markDirty() }
        assertEquals(1, f.opened.size)
        assertEquals(7L, f.opened.single().first)
        assertEquals(listOf(250L), f.queue.delayed.values.toList())
        f.queue.run()
        assertEquals(1, f.host.boards)
        assertFalse(f.controller.dirty)
        assertTrue(f.queue.delayed.isEmpty())
    }

    @Test
    fun liveConversationUsesTheExistingLiveSnapshotPathWithoutABoardRefresh() {
        val f = Fixture()
        f.host.state = f.host.state.copy(live = true, screen = "OpenCode")
        f.controller.markDirty()
        assertEquals(listOf(0L), f.queue.delayed.values.toList())
        f.queue.run()
        assertEquals(1, f.host.live)
        assertEquals(0, f.host.boards)
    }

    @Test
    fun motionAndEditingDeferRenderingWithoutConsumingTheDirtySnapshot() {
        val f = Fixture()
        f.host.state = f.host.state.copy(moving = true)
        f.controller.markDirty()
        f.queue.run()
        assertTrue(f.controller.dirty)
        assertEquals(listOf(250L), f.queue.delayed.values.toList())
        f.host.state = f.host.state.copy(moving = false, blocked = true)
        f.queue.run()
        assertEquals(listOf(1000L), f.queue.delayed.values.toList())
        f.host.state = f.host.state.copy(blocked = false)
        f.queue.run()
        assertEquals(1, f.host.boards)
    }

    @Test
    fun offlineStateWaitsForTheHealthMonitorInsteadOfSpinningOrDiscardingEvents() {
        val f = Fixture()
        f.host.state = f.host.state.copy(online = false)
        f.controller.markDirty()
        f.queue.run()
        assertTrue(f.controller.dirty)
        assertTrue(f.queue.delayed.isEmpty())
        f.host.state = f.host.state.copy(online = true)
        f.controller.markDirty()
        f.queue.run()
        assertEquals(1, f.host.boards)
    }

    @Test
    fun overlappingReadsArePreventedUntilTheExistingReadCompletes() {
        val f = Fixture()
        f.controller.started()
        f.controller.markDirty()
        f.queue.run()
        assertEquals(0, f.host.boards)
        assertEquals(listOf(1000L), f.queue.delayed.values.toList())
        f.controller.finished()
        f.queue.run()
        assertEquals(1, f.host.boards)
    }

    @Test
    fun stopDropsScheduledWorkAndRejectsLateStreamCallbacks() {
        val f = Fixture()
        f.controller.start(true)
        val stream = f.opened.single().second
        stream.changed()
        f.controller.stop()
        f.queue.deliver()
        assertTrue(stream.closed)
        assertFalse(f.controller.dirty)
        assertFalse(f.controller.connected())
        assertTrue(f.queue.delayed.isEmpty())
    }

    @Test
    fun serverRestartAndCursorRewindReplaceTheStreamButOrdinarySnapshotsDoNot() {
        val f = Fixture()
        f.controller.start(false)
        val original = f.host.data!!
        var fresh = JSONObject().put("boot_id", "boot").put("event_cursor", 8)
        f.host.data = fresh
        f.controller.update(fresh, original)
        assertEquals(1, f.opened.size)
        val restart = JSONObject().put("boot_id", "other").put("event_cursor", 9)
        f.host.data = restart
        f.controller.update(restart, fresh)
        assertTrue(f.opened[0].second.closed)
        assertEquals(2, f.opened.size)
        fresh = JSONObject().put("boot_id", "other").put("event_cursor", 3)
        f.host.data = fresh
        f.controller.update(fresh, restart)
        assertTrue(f.opened[1].second.closed)
        assertEquals(3L, f.opened.last().first)
    }

    @Test
    fun failedStreamStartLeavesExplicitRefreshAvailableWithoutAnAutomaticRetryLoop() {
        val queue = Queue()
        val host = Host()
        var attempts = 0
        val controller =
            ActivitySnapshotRefresh(queue, host) { _, _ ->
                attempts++
                throw IllegalStateException("offline")
            }
        controller.start(true)
        assertEquals(1, attempts)
        assertFalse(controller.connected())
        assertTrue(queue.delayed.isEmpty())
        controller.markDirty()
        queue.run()
        assertEquals(1, host.boards)
        assertEquals(1, attempts)
    }

    @Test
    fun transportFailureCanDeferWithoutSchedulingAndUnsupportedScreensDoNotRebuild() {
        val f = Fixture()
        f.controller.defer()
        assertTrue(f.controller.dirty)
        assertTrue(f.queue.delayed.isEmpty())
        f.host.state = f.host.state.copy(screen = "Anmeldung")
        f.controller.schedule(250)
        f.queue.run()
        assertTrue(f.controller.dirty)
        assertEquals(0, f.host.boards)
        assertEquals(listOf(1000L), f.queue.delayed.values.toList())
    }
}
