package dev.yoloforge.mobile

import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put

data class ChatViewportState(
    val anchor: String? = null,
    val offset: Int = 0,
    val following: Boolean = true,
    val scrollY: Int = 0,
    val expanded: Set<String> = emptySet(),
)

internal object ChatViewportCodec {
    fun save(route: String, viewport: ChatViewportState): String =
        buildJsonObject {
                put("route", route)
                viewport.anchor?.let { put("anchor", it) }
                put("offset", viewport.offset)
                put("following", viewport.following)
                put("scrollY", viewport.scrollY)
                put("expanded", JsonArray(viewport.expanded.map(::JsonPrimitive)))
            }
            .toString()

    fun restore(encoded: String?, route: String): ChatViewportState {
        val value = encoded?.let { savedJson.decodeOrNull<JsonObject>(it) }
        if (value == null || value.primitive("route")?.contentOrNull != route) {
            return ChatViewportState()
        }
        val expanded = value["expanded"] as? JsonArray
        return ChatViewportState(
            anchor = value.primitive("anchor")?.contentOrNull,
            offset = value.primitive("offset")?.intOrNull ?: 0,
            following = value.primitive("following")?.booleanOrNull ?: true,
            scrollY = (value.primitive("scrollY")?.intOrNull ?: 0).coerceAtLeast(0),
            expanded =
                expanded.orEmpty().mapNotNull { (it as? JsonPrimitive)?.contentOrNull }.toSet(),
        )
    }

    private fun JsonObject.primitive(key: String) = this[key] as? JsonPrimitive
}

@Serializable
internal data class ReplyTabState(val route: String, val version: String, val index: Int) {
    fun encode(): String = savedJson.encodeToString(this)

    companion object {
        fun decode(encoded: String): ReplyTabState? = savedJson.decodeOrNull(encoded)
    }
}

private val savedJson = Json { ignoreUnknownKeys = true }

private inline fun <reified T> Json.decodeOrNull(encoded: String): T? =
    try {
        decodeFromString<T>(encoded)
    } catch (_: SerializationException) {
        null
    }
