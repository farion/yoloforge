package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/** Entry editor retained by its host ViewModel. Secret-bearing drafts remain memory-only. */
class SettingsEntryEditor(private val scope: CoroutineScope) {
    private var operation: Job? = null
    private var generation = 0L
    private var requestInput: JsonObject? = null
    private var requestId: String? = null
    var title by mutableStateOf<String?>(null)
        private set

    var key by mutableStateOf<String?>(null)
        private set

    var draft by mutableStateOf(JsonObject(emptyMap()))
        private set

    private var baseline = draft
    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf<String?>(null)
        private set

    var result by mutableStateOf<JsonElement?>(null)
        private set

    var incoming by mutableStateOf<JsonObject?>(null)
        private set

    var confirmDiscard by mutableStateOf(false)
    val changed
        get() = draft != baseline

    fun unchangedExcept(vararg fields: String): Boolean =
        draft.filterKeys { it !in fields } == baseline.filterKeys { it !in fields }

    fun open(title: String, key: String?, value: JsonObject) {
        if (this.title != null) return
        this.title = title
        this.key = key
        draft = value
        baseline = value
        error = null
        result = null
    }

    fun edit(field: String, value: JsonElement) {
        if (!busy) draft = JsonObject(draft + (field to value))
    }

    fun initialize(field: String, value: JsonElement) {
        if (draft[field] == baseline[field]) draft = JsonObject(draft + (field to value))
        baseline = JsonObject(baseline + (field to value))
    }

    fun receiveConflict(value: JsonObject) {
        incoming = value
    }

    fun resolveConflict(keepEdits: Boolean) {
        if (busy) return
        val latest = incoming ?: return
        draft = if (keepEdits) mergeSettingsEdits(baseline, draft, latest) else latest
        baseline = latest
        incoming = null
        requestInput = null
        requestId = null
        result = null
        error = null
    }

    fun retainKey(key: String) {
        this.key = key
    }

    fun clearResult() {
        if (!busy) result = null
    }

    fun stableRequestId(candidate: String): String {
        if (requestInput != draft) {
            requestInput = draft
            requestId = candidate
        }
        return requireNotNull(requestId)
    }

    fun cancelOperation() {
        generation++
        operation?.cancel()
        operation = null
        busy = false
    }

    fun close(force: Boolean = false) {
        if (busy) return
        if (changed && !force) {
            confirmDiscard = true
            return
        }
        title = null
        key = null
        draft = JsonObject(emptyMap())
        baseline = draft
        error = null
        result = null
        incoming = null
        confirmDiscard = false
        requestInput = null
        requestId = null
    }

    fun submit(action: suspend (JsonObject) -> JsonElement, success: (JsonElement) -> Unit) {
        if (busy || incoming != null) return
        val input = draft
        val started = ++generation
        busy = true
        error = null
        operation =
            scope.launch {
                try {
                    val response = action(input)
                    if (generation != started) return@launch
                    result = response
                    busy = false
                    success(response)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    if (generation == started)
                        error =
                            failure.message
                                ?: "Speichern fehlgeschlagen. Eingaben bleiben erhalten."
                } finally {
                    if (generation == started) busy = false
                }
            }
    }
}
