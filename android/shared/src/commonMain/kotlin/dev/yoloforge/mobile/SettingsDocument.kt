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
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

/** Volatile, connection-scoped drafts. Never serialize this store or log its documents. */
class SettingsDocumentStore(private val scope: CoroutineScope) {
    private val documents = mutableMapOf<String, SettingsDocument>()

    fun document(connection: String, path: String): SettingsDocument =
        documents.getOrPut("$connection\n$path") { SettingsDocument(scope) }

    fun forgetConnection(connection: String) {
        documents.keys
            .filter { it.startsWith("$connection\n") }
            .forEach { documents.remove(it)?.dispose() }
    }

    fun clear() {
        documents.values.forEach(SettingsDocument::dispose)
        documents.clear()
    }
}

class SettingsDocument internal constructor(private val scope: CoroutineScope) {
    private var operation: Job? = null
    private var stale = false
    private var invalidation = 0L
    private var pendingRead: (suspend () -> JsonObject)? = null
    var saved by mutableStateOf<JsonObject?>(null)
        private set

    var draft by mutableStateOf<JsonObject?>(null)
        private set

    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf<String?>(null)
        private set

    var confirmed by mutableStateOf(false)
        private set

    var incoming by mutableStateOf<JsonObject?>(null)
        private set

    var resetVersion by mutableStateOf(0L)
        private set

    private var retryId: String? = null
    private var retryDraft: JsonObject? = null
    private var retryBaseline: JsonObject? = null

    val changed: Boolean
        get() = draft != saved

    fun edit(key: String, value: JsonElement) {
        val current = draft ?: return
        draft = JsonObject(current + (key to value))
        confirmed = false
    }

    fun replace(value: JsonObject) {
        draft = value
        confirmed = false
    }

    fun receiveConflict(value: JsonObject) {
        incoming = value
        confirmed = false
    }

    fun invalidate() {
        stale = true
        invalidation++
    }

    fun discard() {
        if (busy) return
        incoming?.let { saved = it }
        incoming = null
        draft = saved
        error = null
        confirmed = false
        clearRetry()
        resetVersion++
    }

    /** Explicitly reapply only edited fields, never overwrite unrelated server changes. */
    fun reapply() {
        if (busy) return
        val latest = incoming ?: return
        val baseline = saved ?: return
        val edited = draft ?: return
        draft = mergeSettingsEdits(baseline, edited, latest)
        saved = latest
        incoming = null
        error = null
        confirmed = false
        clearRetry()
        resetVersion++
    }

    fun load(read: suspend () -> JsonObject, force: Boolean = false) {
        if (busy) {
            if (force || stale) pendingRead = read
            return
        }
        if (saved != null && !force && !stale) return
        val started = invalidation
        busy = true
        operation =
            scope.launch {
                try {
                    val value = read()
                    stale = invalidation != started
                    if (changedAgainstPrevious && value != saved) {
                        if (value == draft) {
                            saved = value
                            draft = value
                            incoming = null
                            clearRetry()
                            resetVersion++
                        } else incoming = value
                    } else if (!changedAgainstPrevious) {
                        saved = value
                        draft = value
                        incoming = null
                        clearRetry()
                        resetVersion++
                    }
                    error = null
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    error = failure.message ?: "Einstellungen konnten nicht geladen werden."
                } finally {
                    busy = false
                    reloadPending()
                }
            }
    }

    private val changedAgainstPrevious: Boolean
        get() = draft != null && draft != saved

    fun save(requestId: String, write: suspend (JsonObject, JsonObject, String) -> JsonObject) {
        val baseline = saved ?: return
        val submitted = draft ?: return
        if (busy || baseline == submitted || incoming != null) return
        if (retryDraft != submitted || retryBaseline != baseline) {
            retryId = requestId
            retryDraft = submitted
            retryBaseline = baseline
        }
        val id = requireNotNull(retryId)
        busy = true
        error = null
        confirmed = false
        operation =
            scope.launch {
                try {
                    val result = write(baseline, submitted, id)
                    saved = result
                    // Preserve newer field edits while adopting server-generated fields and
                    // revision.
                    val latest = draft ?: submitted
                    draft = mergeSettingsEdits(submitted, latest, result)
                    clearRetry()
                    resetVersion++
                    confirmed = true
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    error =
                        failure.message ?: "Speichern fehlgeschlagen. Eingaben bleiben erhalten."
                } finally {
                    busy = false
                    reloadPending()
                }
            }
    }

    private fun clearRetry() {
        retryId = null
        retryDraft = null
        retryBaseline = null
    }

    private fun reloadPending() {
        val read = pendingRead ?: return
        pendingRead = null
        load(read, force = true)
    }

    internal fun dispose() {
        pendingRead = null
        operation?.cancel()
        saved = null
        draft = null
        incoming = null
        error = null
        clearRetry()
    }
}

internal fun JsonObject.string(key: String) = (get(key) as? JsonPrimitive)?.contentOrNull.orEmpty()

internal fun JsonObject.objectAt(key: String) = get(key) as? JsonObject ?: JsonObject(emptyMap())

internal fun mergeSettingsEdits(
    baseline: JsonObject,
    edited: JsonObject,
    latest: JsonObject,
): JsonObject =
    JsonObject(
        latest.toMutableMap().apply {
            (baseline.keys + edited.keys)
                .filter { baseline[it] != edited[it] }
                .forEach { key ->
                    val before = baseline[key]
                    val after = edited[key]
                    val remote = latest[key]
                    when {
                        after == null -> remove(key)
                        before is JsonObject && after is JsonObject && remote is JsonObject ->
                            put(key, mergeSettingsEdits(before, after, remote))
                        else -> put(key, after)
                    }
                }
        }
    )
