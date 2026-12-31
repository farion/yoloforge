package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import java.lang.ref.WeakReference
import org.json.JSONObject

/** Activity-scoped connection state; owns no Activity or View references. */
internal class ConnectionViewModel : ViewModel() {
    private val repository = ConnectionRepository(viewModelScope)
    val state = repository.state
    // The legacy client's diagnostic callback belongs to an Activity.
    private var client = WeakReference<Api>(null)
    private var source: LegacyConnectionDetailsSource? = null

    fun present(
        next: Api?,
        vault: Vault,
        online: Boolean,
        caption: String,
        color: Int,
        active: Boolean,
        internet: Boolean,
        snapshot: JSONObject?,
    ) {
        if (next == null || client.get() !== next) {
            client = WeakReference(next)
            source = next?.let { LegacyConnectionDetailsSource(it, vault) }
        }
        repository.present(
            ConnectionUiState(
                endpoint = next?.base.orEmpty(),
                caption = caption,
                color = color,
                active = active,
                internet = internet,
                serverVersion = snapshot?.optString("server_version") ?: "",
            ),
            source,
            online,
        )
    }

    fun refreshDetails() = repository.refreshDetails()

    fun clear() {
        client.clear()
        source = null
        repository.clear()
    }
}
