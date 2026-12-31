package dev.yoloforge.mobile

import org.json.JSONObject

/** Projected receipts, not an inference from the agent's completion or its cache. */
internal data class ChatCheckoutBadge(val label: String, val color: Int) {
    companion object {
        fun from(direct: JSONObject?): ChatCheckoutBadge? {
            val status = direct?.optJSONObject("checkout_sync") ?: return null
            return when (status.optString("state")) {
                "running" -> ChatCheckoutBadge("Synchronisierung läuft", FactoryStyle.BLUE)
                "available" -> ChatCheckoutBadge("Lokal verfügbar", FactoryStyle.GREEN)
                "failed" ->
                    ChatCheckoutBadge(
                        "Synchronisierung fehlgeschlagen – ${status.optString("error")}",
                        FactoryStyle.RED,
                    )
                else -> null
            }
        }
    }
}
