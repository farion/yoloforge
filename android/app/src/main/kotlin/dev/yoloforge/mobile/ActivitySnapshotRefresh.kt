package dev.yoloforge.mobile

import org.json.JSONObject

internal data class SnapshotRefreshView(
    val foreground: Boolean,
    val online: Boolean,
    val live: Boolean,
    val moving: Boolean,
    val blocked: Boolean,
    val screen: String?,
)

/** Lifecycle-owned event reconciliation. Views only project state; they never start this loop. */
internal class ActivitySnapshotRefresh(
    private val scheduler: Scheduler,
    private val host: Host,
    private val streams: StreamFactory = StreamFactory { cursor, changed ->
        val events =
            SnapshotEvents(
                host.api(),
                cursor,
                changed,
                { scheduler.ui { if (host.view().foreground) host.statisticsChanged(it) } },
                { id, archive ->
                    scheduler.ui { if (host.view().foreground) host.archiveChanged(id, archive) }
                },
                { release ->
                    scheduler.ui { if (host.view().foreground) host.releaseChanged(release) }
                },
                { intent ->
                    scheduler.ui { if (host.view().foreground) host.intentChanged(intent) }
                },
            )
        object : Stream {
            override fun connected(): Boolean = events.connected()

            override fun close() {
                events.close()
            }
        }
    },
) {
    interface Scheduler {
        fun ui(action: () -> Unit)

        fun delayed(action: Runnable, delay: Long)

        fun remove(action: Runnable)
    }

    interface Host {
        fun snapshot(): JSONObject?

        fun view(): SnapshotRefreshView

        fun api(): Api

        fun liveSnapshot()

        fun refresh()

        fun statisticsChanged(id: String) {}

        fun archiveChanged(id: String, archive: JSONObject) {}

        fun releaseChanged(release: JSONObject) {}

        fun intentChanged(intent: JSONObject) {}
    }

    interface Stream : AutoCloseable {
        fun connected(): Boolean

        override fun close()
    }

    fun interface StreamFactory {
        fun open(cursor: Long, changed: () -> Unit): Stream
    }

    private var stream: Stream? = null
    private var watch = 0
    var dirty = false
        private set

    private var scheduled = false
    private var running = false
    private val refresh = Runnable { reconcile() }

    fun connected(): Boolean = stream?.connected() == true

    fun started() {
        running = true
    }

    fun finished() {
        running = false
    }

    fun defer() {
        dirty = true
    }

    fun stop() {
        watch++
        scheduler.remove(refresh)
        scheduled = false
        stream?.close()
        stream = null
        dirty = false
    }

    fun start(reconcile: Boolean) {
        val snapshot = host.snapshot() ?: return
        if (!host.view().foreground || stream != null || !snapshot.has("event_cursor")) return
        try {
            val current = ++watch
            stream =
                streams.open(
                    snapshot.optLong("event_cursor"),
                    { scheduler.ui { if (current == watch) markDirty() } },
                )
            if (reconcile) markDirty()
        } catch (_: Exception) {
            // The independent health monitor and explicit refresh remain available.
        }
    }

    fun update(fresh: JSONObject, previous: JSONObject?) {
        if (
            stream != null &&
                previous != null &&
                (IntentFlow.field(fresh, "boot_id") != IntentFlow.field(previous, "boot_id") ||
                    fresh.optLong("event_cursor") < previous.optLong("event_cursor"))
        )
            stop()
        start(false)
    }

    fun markDirty() {
        dirty = true
        schedule(if (host.view().live) 0 else 250)
    }

    fun schedule(delay: Long) {
        if (scheduled) return
        scheduled = true
        scheduler.delayed(refresh, delay)
    }

    private fun reconcile() {
        scheduled = false
        val view = host.view()
        if (!dirty || !view.foreground || !view.online) return
        if (view.moving) {
            schedule(250)
            return
        }
        if (running || view.blocked || view.screen !in SCREENS) {
            schedule(1000)
            return
        }
        dirty = false
        if (view.live) host.liveSnapshot() else host.refresh()
    }

    companion object {
        private val SCREENS =
            setOf(
                "Overview",
                "Chats",
                "Intents",
                "Intent",
                "Agenten",
                "Infrastructure",
                "Releases",
                "Synchronisierung",
                "Log",
                "OpenCode",
            )
    }
}
