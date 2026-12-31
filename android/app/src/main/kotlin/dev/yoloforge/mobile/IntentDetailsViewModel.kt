package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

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
            val next =
                data.optLong("next_before").takeIf { it > 0 && (before == 0L || it < before) }
            val entries =
                IntentFlow.records(data.getJSONArray("entries"))
                    .filter { it.optString("message") != IntentFlow.DISCUSSION_OPEN_NOTE }
                    .map(::historyEntry)
            return IntentHistoryPage(entries, next)
        }
    }
}

private fun historyEntry(event: JSONObject): IntentHistoryEntry =
    IntentHistoryEntry(
        event.optLong("created_unix_ms"),
        listOf(IntentFlow.field(event, "message"), IntentFlow.field(event, "log"))
            .filter(String::isNotEmpty)
            .joinToString("\n")
            .ifEmpty { event.toString() },
        IntentFlow.field(event, "level"),
        IntentFlow.field(event, "factory_order"),
        IntentFlow.field(event, "command_id"),
    )

internal data class CompleteIntentDetails(
    val payload: JSONObject,
    val settings: JSONObject,
    val history: IntentHistoryPage,
    val context: JSONObject? = null,
) {
    val model: JSONObject?
        get() = settings.optJSONObject("models")?.optJSONObject("implementer")

    companion object {
        fun read(id: String, request: (String) -> JSONObject): CompleteIntentDetails {
            val read = readCompleteIntentDocument(id, request)
            val document = requireNotNull(read.document)
            val entries = read.events.getJSONArray("entries")
            return CompleteIntentDetails(
                document.getJSONObject("payload"),
                document.getJSONObject("settings"),
                IntentHistoryPage(
                    List(entries.length()) { index ->
                        entries.optJSONObject(index)?.let(::historyEntry)
                            ?: IntentHistoryEntry(0, entries.get(index).toString(), "", "", "")
                    }
                ),
                read.context,
            )
        }

        fun cached(
            ticket: JSONObject,
            state: IntentHistoryState,
            published: Boolean,
        ): CompleteIntentDetails? {
            if (!published || state.page == null) return null
            val payload = state.details.payload ?: return null
            val settings = state.details.settings ?: return null
            val revision = ticket.optLong("revision")
            if (
                payload.optString("id") != ticket.optString("id") ||
                    payload.optLong("revision") != revision ||
                    settings.optLong("revision") != revision
            )
                return null
            return CompleteIntentDetails(
                payload,
                settings,
                IntentHistoryPage(state.events.values.reversed().map(::historyEntry)),
            )
        }
    }
}

internal data class IntentDetailReads(
    val history: IntentDetailHistory = IntentDetailHistory(),
    val model: JSONObject? = null,
    val modelFailed: Boolean = false,
)

/** Read-only, page-scoped jobs. Actions and request IDs remain in the existing write path. */
internal class IntentDetailsViewModel : ViewModel() {
    private val current = MutableStateFlow(IntentDetailReads())
    val state = current.asStateFlow()
    private var historyJob: Job? = null
    private var modelJob: Job? = null
    private var repository: IntentDetailsReader? = null

    fun open(
        repository: IntentDetailsReader,
        autoHistory: Boolean,
        model: Boolean,
        history: Boolean = true,
    ) {
        close()
        this.repository = repository
        if (history) current.value = IntentDetailReads(IntentDetailHistory(before = 0L))
        if (autoHistory) loadHistory()
        if (model)
            modelJob =
                viewModelScope.launch {
                    try {
                        val selection = repository.models()
                        ensureActive()
                        current.value = current.value.copy(model = selection)
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        ensureActive()
                        current.value = current.value.copy(modelFailed = true)
                    }
                }
    }

    fun loadHistory() {
        val reader = repository ?: return
        val value = current.value.history
        val before = value.before ?: return
        if (value.loading) return
        current.value = current.value.copy(history = value.copy(loading = true, error = null))
        historyJob =
            viewModelScope.launch {
                try {
                    val page = reader.history(before)
                    ensureActive()
                    current.value = current.value.copy(history = value.after(page))
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    ensureActive()
                    current.value =
                        current.value.copy(
                            history = value.copy(error = "Verlauf konnte nicht geladen werden.")
                        )
                }
            }
    }

    fun close() {
        historyJob?.cancel()
        modelJob?.cancel()
        repository = null
        historyJob = null
        modelJob = null
        current.value = IntentDetailReads()
    }
}
