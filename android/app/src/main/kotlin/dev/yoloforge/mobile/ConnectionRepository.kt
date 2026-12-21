package dev.yoloforge.mobile

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.runInterruptible

/**
 * Cached connection projection. Presentation and subscriptions never trigger I/O.
 * The existing background connection monitor drives refreshes.
 */
internal class ConnectionRepository(
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    private val mutableState = MutableStateFlow(ConnectionUiState())
    val state = mutableState.asStateFlow()
    private var source: ConnectionDetailsSource? = null

    fun present(observation: ConnectionUiState) {
        if (mutableState.value.endpoint != observation.endpoint) source = null
        mutableState.update { previous ->
            if (previous.endpoint == observation.endpoint) {
                observation.copy(pendingCount = previous.pendingCount, role = previous.role)
            } else {
                observation
            }
        }
    }

    fun select(next: ConnectionDetailsSource) {
        if (source === next) return
        source = next
        mutableState.update {
            it.copy(endpoint = next.endpoint, pendingCount = null, role = null)
        }
    }

    suspend fun refresh() {
        val requested = source ?: return
        val details = runInterruptible(io) { requested.read() }
        currentCoroutineContext().ensureActive()
        // A late response from another credential/session must never be shown.
        if (source !== requested) return
        mutableState.update {
            it.copy(pendingCount = details.pendingCount, role = details.role)
        }
    }

    fun clear() {
        source = null
        mutableState.value = ConnectionUiState()
    }
}
