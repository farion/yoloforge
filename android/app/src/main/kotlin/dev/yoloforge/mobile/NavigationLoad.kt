package dev.yoloforge.mobile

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

    // runInterruptible interrupts only this reader; runBlocking propagates it to its Ktor call.
    @Synchronized
    fun cancel() {
        isCancelled = true
        task?.cancel()
    }

    @Synchronized fun cancelled(): Boolean = isCancelled || task?.isCancelled == true

    companion object {
        private val current = ThreadLocal<NavigationLoad>()

        /** Capture on the read thread and validate again when the UI actually consumes a result. */
        fun delivery(action: () -> Unit): () -> Unit {
            val owner = current.get()
            return { if (owner == null || !owner.cancelled()) action() }
        }

        fun checkActive() {
            if (current.get()?.cancelled() == true)
                throw InterruptedException("Navigation cancelled")
        }
    }
}
