package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import org.json.JSONObject

/** Activity-scoped connection state; owns no Activity or View references. */
internal class ConnectionViewModel : ViewModel() {
    private val repository = ConnectionRepository<Api>(viewModelScope)
    val state = repository.state

    fun present(
        next: Api?,
        vault: Vault,
        online: Boolean,
        caption: String,
        color: Int,
        active: Boolean,
        internet: Boolean,
        snapshot: JSONObject?,
    ) =
        repository.present(
            ConnectionUiState(
                endpoint = next?.base.orEmpty(),
                caption = caption,
                color = color,
                active = active,
                internet = internet,
                serverVersion = snapshot?.optString("server_version") ?: "",
            ),
            next,
            online,
        ) {
            LegacyConnectionDetailsSource(it, vault)
        }

    fun refreshDetails() = repository.refreshDetails()

    fun clear() = repository.clear()
}
