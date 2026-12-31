package dev.yoloforge.mobile

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Present and refresh on the same UI dispatcher as the owning scope. */
class ConnectionRepository<Session : Any>(private val scope: CoroutineScope) {
    private val mutableState = MutableStateFlow(ConnectionUiState())
    val state = mutableState.asStateFlow()
    private var source: ConnectionDetailsSource<Session>? = null
    private var online = false
    private var refresh: Job? = null

    /** A retry can still show an active connection indicator while the server is offline. */
    fun present(
        observation: ConnectionUiState,
        session: Session?,
        online: Boolean,
        sourceFor: (Session) -> ConnectionDetailsSource<Session>?,
    ) {
        val selected =
            session
                ?.let { source?.takeIf { it.session === session } ?: sourceFor(it) }
                ?.takeIf { it.endpoint == observation.endpoint }
        val sameSession = selected != null && selected === source
        if (!sameSession || !online) {
            refresh?.cancel()
            refresh = null
        }
        source = selected
        this.online = online
        val cached = mutableState.value.takeIf { sameSession }
        mutableState.value =
            observation.copy(
                internet = online && observation.internet,
                pendingCount = cached?.pendingCount,
                role = cached?.role,
            )
    }

    /** Only the background monitor requests details. Collecting state never starts a read. */
    fun refreshDetails() {
        val requested = source ?: return
        if (!online || refresh?.isActive == true) return
        val job =
            scope.launch(start = CoroutineStart.LAZY) {
                val details = requested.load()
                ensureActive()
                mutableState.update {
                    it.copy(pendingCount = details.pendingCount, role = details.role)
                }
            }
        refresh = job
        job.start()
    }

    fun clear() = present(ConnectionUiState(), null, online = false) { null }
}
