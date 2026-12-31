package dev.yoloforge.mobile

import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Serial, cancellable history reads. It never owns delivery writes or outbox retries. */
internal class ConversationReadScope(
    parent: CoroutineScope,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : AutoCloseable {
    constructor(owner: LifecycleOwner) : this(owner.lifecycleScope)

    private val scope = CoroutineScope(SupervisorJob(parent.coroutineContext[Job]) + dispatcher)
    private val serial = Mutex()

    fun submit(read: () -> Unit) {
        scope.launch { serial.withLock { runInterruptible { read() } } }
    }

    fun navigation(read: () -> Unit) {
        scope.launch { runInterruptible { read() } }
    }

    override fun close() {
        scope.cancel()
    }
}
