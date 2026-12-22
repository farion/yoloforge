package dev.yoloforge.mobile

import org.json.JSONObject

/** Project only the advertised startup policy, never location or connection health. */
internal object RunnerRole {
    private const val NO_INTENTS = "no-intents-v1"

    @JvmStatic fun noIntents(runner: JSONObject?): Boolean {
        val capabilities = runner?.optJSONArray("capabilities") ?: return false
        return (0 until capabilities.length()).any { capabilities.optString(it) == NO_INTENTS }
    }

    @JvmStatic fun icon(runner: JSONObject?): Int =
        if (noIntents(runner)) R.drawable.ic_chat_circle_text else R.drawable.ic_cpu

    @JvmStatic fun label(runner: JSONObject?): String =
        if (noIntents(runner)) "Nur Chats" else "Chats & Intents"
}
