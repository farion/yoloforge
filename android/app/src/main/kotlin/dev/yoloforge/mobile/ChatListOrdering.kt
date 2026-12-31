package dev.yoloforge.mobile

import org.json.JSONObject

/** Same descending (creation time, UUID) key as the desktop session list and its cursor. */
internal object ChatListOrdering {
    fun ordered(chats: List<JSONObject>): List<JSONObject> =
        chats.sortedWith(
            compareByDescending<JSONObject> { it.optLong("created_unix_ms") }
                .thenByDescending { it.optString("id") }
        )
}
