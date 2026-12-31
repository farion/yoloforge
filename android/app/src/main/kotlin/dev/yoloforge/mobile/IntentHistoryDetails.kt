package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/**
 * Details have independent failures: a missing settings response must not discard native history,
 * receipts, or a successfully loaded original prompt.
 */
internal data class IntentHistoryDetails(
    val payload: JSONObject? = null,
    val settings: JSONObject? = null,
    val mcps: JSONArray? = null,
    val settingsUnavailable: Boolean = false,
    val errors: Map<String, String> = emptyMap(),
) {
    fun refresh(
        revision: Long,
        force: Boolean,
        payloadRead: () -> JSONObject,
        settingsRead: () -> JSONObject?,
        mcpRead: () -> JSONArray,
    ): IntentHistoryDetails {
        var payload = payload
        var settings = settings
        var mcps = mcps
        var unavailable = settingsUnavailable
        val errors = errors.toMutableMap()
        fun read(key: String, action: () -> Unit) {
            if (!force && key in errors) return
            try {
                action()
                errors.remove(key)
            } catch (cancelled: InterruptedException) {
                throw cancelled
            } catch (failure: Exception) {
                errors[key] = failure.message ?: failure.javaClass.simpleName
            }
        }
        if (force || payload == null || payload.optLong("revision") < revision)
            read("prompt") { payload = payloadRead() }
        if (force || !unavailable && (settings == null || settings.optLong("revision") < revision))
            read("settings") {
                settings = settingsRead()
                unavailable = settings == null
            }
        if (
            settings?.optJSONArray("local_mcps")?.length()?.let { it > 0 } == true &&
                (force || mcps == null)
        ) {
            read("mcps") { mcps = mcpRead() }
        }
        return IntentHistoryDetails(payload, settings, mcps, unavailable, errors)
    }
}
