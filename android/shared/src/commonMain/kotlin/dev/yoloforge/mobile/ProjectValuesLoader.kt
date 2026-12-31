package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

sealed interface ProjectValuesState {
    data object Idle : ProjectValuesState

    data object Loading : ProjectValuesState

    data class Ready(val data: ProjectValuesData) : ProjectValuesState

    data object Failed : ProjectValuesState
}

/** Volatile read state. Call load and close on the UI thread; completions use the UI scope. */
class ProjectValuesLoader(private val uiScope: CoroutineScope) {
    private val current = MutableStateFlow<ProjectValuesState>(ProjectValuesState.Idle)
    val state = current.asStateFlow()
    private var request = 0L
    private var job: Job? = null
    private var scope: String? = null
    private var reader: (suspend () -> ProjectValuesData)? = null

    fun load(read: suspend () -> ProjectValuesData, scope: String? = null) {
        close()
        this.scope = scope
        reader = read
        val started = request
        current.value = ProjectValuesState.Loading
        job =
            uiScope.launch {
                try {
                    val data = read()
                    if (request == started) current.value = ProjectValuesState.Ready(data)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    if (request == started) current.value = ProjectValuesState.Failed
                }
            }
    }

    fun mutationCompleted(scope: String) {
        uiScope.launch {
            if (this@ProjectValuesLoader.scope != scope) return@launch
            reader?.let { load(it, scope) }
        }
    }

    fun close() {
        request++
        job?.cancel()
        job = null
        scope = null
        reader = null
        current.value = ProjectValuesState.Idle
    }
}
