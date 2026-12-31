package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

internal sealed interface ProjectValuesState {
    data object Idle : ProjectValuesState

    data object Loading : ProjectValuesState

    data class Ready(val data: JSONObject) : ProjectValuesState

    data object Failed : ProjectValuesState
}

internal class ProjectValuesRepository(private val read: () -> JSONObject) {
    suspend fun load(): JSONObject = withContext(Dispatchers.IO) { read() }
}

/** Volatile read state only: no saved state, writes, credentials or automatic retries. */
internal class ProjectValuesViewModel : ViewModel() {
    private val current = MutableStateFlow<ProjectValuesState>(ProjectValuesState.Idle)
    val state = current.asStateFlow()
    private var request = 0L
    private var job: Job? = null
    private var scope: String? = null
    private var reader: (suspend () -> JSONObject)? = null

    fun load(read: suspend () -> JSONObject) = load(read, null)

    fun load(read: suspend () -> JSONObject, scope: String?) {
        close()
        this.scope = scope
        reader = read
        val started = request
        current.value = ProjectValuesState.Loading
        job =
            viewModelScope.launch {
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
        viewModelScope.launch {
            if (this@ProjectValuesViewModel.scope != scope) return@launch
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
