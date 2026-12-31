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

internal data class IntentHistoryEntry(
    val time: Long,
    val message: String,
    val level: String,
    val factoryOrder: String,
    val command: String,
)

internal data class IntentHistoryPage(val entries: List<IntentHistoryEntry>, val next: Long?)

internal interface IntentDetailsReader {
    suspend fun history(before: Long): IntentHistoryPage

    suspend fun models(): JSONObject?
}

internal class IntentDetailsRepository(
    private val historyRead: (Long) -> JSONObject,
    private val modelRead: () -> JSONObject?,
) : IntentDetailsReader {
    override suspend fun history(before: Long): IntentHistoryPage =
        withContext(Dispatchers.IO) { historyPage(historyRead(before), before) }

    override suspend fun models(): JSONObject? =
        withContext(Dispatchers.IO) { modelRead()?.optJSONObject("implementer") }

    companion object {
        fun historyPage(data: JSONObject, before: Long): IntentHistoryPage {
            val array = data.getJSONArray("entries")
            val entries =
                (0 until array.length())
                    .mapNotNull { array.optJSONObject(it) }
                    .filter { it.optString("message") != IntentFlow.DISCUSSION_OPEN_NOTE }
                    .map {
                        IntentHistoryEntry(
                            it.optLong("created_unix_ms"),
                            it.optString("message"),
                            it.optString("level"),
                            it.optString("factory_order"),
                            it.optString("command_id"),
                        )
                    }
            val next =
                data.optLong("next_before").takeIf { it > 0 && (before == 0L || it < before) }
            return IntentHistoryPage(entries, next)
        }
    }
}

internal data class IntentDetailReads(
    val entries: List<IntentHistoryEntry> = emptyList(),
    val before: Long? = 0L,
    val loading: Boolean = false,
    val loaded: Boolean = false,
    val historyError: String? = null,
    val model: JSONObject? = null,
    val modelFailed: Boolean = false,
)

/** Read-only, page-scoped jobs. Actions and request IDs remain in the existing write path. */
internal class IntentDetailsViewModel : ViewModel() {
    private val current = MutableStateFlow(IntentDetailReads())
    val state = current.asStateFlow()
    private var scope = 0L
    private var historyJob: Job? = null
    private var modelJob: Job? = null
    private var repository: IntentDetailsReader? = null

    fun open(repository: IntentDetailsReader, autoHistory: Boolean, model: Boolean) {
        close()
        this.repository = repository
        val opened = scope
        if (autoHistory) loadHistory()
        if (model)
            modelJob =
                viewModelScope.launch {
                    try {
                        val selection = repository.models()
                        if (scope == opened) current.value = current.value.copy(model = selection)
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        if (scope == opened) current.value = current.value.copy(modelFailed = true)
                    }
                }
    }

    fun loadHistory() {
        val reader = repository ?: return
        val value = current.value
        val before = value.before ?: return
        if (value.loading) return
        val opened = scope
        current.value = value.copy(loading = true, historyError = null)
        historyJob =
            viewModelScope.launch {
                try {
                    val page = reader.history(before)
                    if (scope == opened)
                        current.value =
                            current.value.copy(
                                entries = current.value.entries + page.entries,
                                before = page.next,
                                loading = false,
                                loaded = true,
                                historyError = null,
                            )
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    if (scope == opened)
                        current.value =
                            current.value.copy(
                                loading = false,
                                historyError = "Verlauf konnte nicht geladen werden.",
                            )
                }
            }
    }

    fun close() {
        scope++
        historyJob?.cancel()
        modelJob?.cancel()
        repository = null
        historyJob = null
        modelJob = null
        current.value = IntentDetailReads()
    }
}
