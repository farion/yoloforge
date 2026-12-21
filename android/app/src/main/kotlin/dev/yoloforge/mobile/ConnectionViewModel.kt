package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.lang.ref.WeakReference

/** Activity-scoped during Java interoperability; owns no Activity or View references. */
internal class ConnectionViewModel : ViewModel() {
    private val repository = ConnectionRepository()
    val state = repository.state
    // The legacy client's diagnostic callback belongs to an Activity.
    private var client = WeakReference<Api>(null)
    private var refresh: Job? = null

    fun present(
        endpoint: String,
        caption: String,
        color: Int,
        active: Boolean,
        internet: Boolean,
        snapshot: JSONObject?,
    ) {
        repository.present(
            ConnectionUiState(
                endpoint = endpoint,
                caption = caption,
                color = color,
                active = active,
                internet = internet,
                serverVersion = snapshot?.optString("server_version") ?: "",
            ),
        )
    }

    /** Called by background connection observations, never by screen entry/recomposition. */
    fun refreshDetails(next: Api, vault: Vault) {
        if (client.get() !== next) {
            refresh?.cancel()
            client = WeakReference(next)
            repository.select(LegacyConnectionDetailsSource(next, vault))
        } else if (refresh?.isActive == true) {
            return
        }
        refresh = viewModelScope.launch { repository.refresh() }
    }

    fun clear() {
        refresh?.cancel()
        client.clear()
        repository.clear()
    }
}
