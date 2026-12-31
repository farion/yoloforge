package dev.yoloforge.mobile

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch

/**
 * Accepted mutations are FIFO process work, not children of a screen or window. No automatic
 * replay.
 */
internal class OperationNotStarted :
    IllegalStateException("Mutation processing stopped before dispatch")

internal class SerialOperations(scope: CoroutineScope) {
    private class Operation(var run: (suspend () -> Unit)?, var failed: ((Throwable) -> Unit)?) {
        fun release() {
            run = null
            failed = null
        }
    }

    private val pending = Channel<Operation>(Channel.UNLIMITED)

    init {
        val consumer =
            scope.launch {
                for (operation in pending) {
                    try {
                        requireNotNull(operation.run).invoke()
                    } catch (failure: Exception) {
                        operation.failed?.invoke(failure)
                        currentCoroutineContext().ensureActive()
                    } finally {
                        operation.release()
                    }
                }
            }
        consumer.invokeOnCompletion {
            pending.close()
            while (true) {
                val operation = pending.tryReceive().getOrNull() ?: break
                try {
                    operation.failed?.invoke(OperationNotStarted())
                } finally {
                    operation.release()
                }
            }
        }
    }

    fun submit(failed: (Throwable) -> Unit, operation: suspend () -> Unit): Boolean =
        pending.trySend(Operation(operation, failed)).isSuccess
}

internal object FactoryOperations {
    private val process = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val mutations = SerialOperations(process)
    val logs = SerialOperations(process)
    val reads = Dispatchers.IO.limitedParallelism(1)
    val previews = Dispatchers.IO.limitedParallelism(2)
}
