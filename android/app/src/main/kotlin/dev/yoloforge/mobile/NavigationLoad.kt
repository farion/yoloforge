package dev.yoloforge.mobile

import java.net.HttpURLConnection
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible

/** A read's cancellation boundary. Delivery writes and other clients never inherit it. */
internal class NavigationLoad(private val io: CoroutineDispatcher = Dispatchers.IO) {
    private var isCancelled = false
    private var connection: HttpURLConnection? = null
    private var task: Job? = null

    fun start(scope: CoroutineScope, read: () -> Unit) {
        val pending =
            synchronized(this) {
                if (isCancelled) return
                scope
                    .launch(io, start = CoroutineStart.LAZY) {
                        runInterruptible {
                            current.set(this@NavigationLoad)
                            try {
                                read()
                            } finally {
                                current.remove()
                            }
                        }
                    }
                    .also { task = it }
            }
        pending.invokeOnCompletion { if (pending.isCancelled) cancel() }
        pending.start()
    }

    fun cancel() {
        val active =
            synchronized(this) {
                isCancelled = true
                task?.cancel()
                connection.also { connection = null }
            }
        // A socket's I/O lock may delay disconnect; never take that lock on the UI thread.
        // Cleanup must survive cancellation/destruction of the read's Activity scope.
        if (active != null) CoroutineScope(io).launch { active.disconnect() }
    }

    @Synchronized fun cancelled(): Boolean = isCancelled || task?.isCancelled == true

    companion object {
        private val current = ThreadLocal<NavigationLoad>()

        /** Capture on the read thread and validate again when the UI actually consumes a result. */
        fun delivery(action: () -> Unit): () -> Unit {
            val owner = current.get()
            return { if (owner == null || !owner.cancelled()) action() }
        }

        fun opened(connection: HttpURLConnection) {
            val load = current.get() ?: return
            synchronized(load) {
                if (load.cancelled()) {
                    connection.disconnect()
                    throw InterruptedException("Navigation cancelled")
                }
                load.connection = connection
            }
        }

        fun closed(connection: HttpURLConnection) {
            val load = current.get() ?: return
            synchronized(load) { if (load.connection === connection) load.connection = null }
        }
    }
}
