package dev.yoloforge.mobile

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONObject

internal data class ChatViewportState(
    val anchor: String? = null,
    val offset: Int = 0,
    val following: Boolean = true,
    val scrollY: Int = 0,
    val expanded: Set<String> = emptySet(),
)

internal data class ConversationUiState(
    val route: String = "",
    val viewport: ChatViewportState = ChatViewportState(),
    val reply: QuestionReplyUiState? = null,
)

/**
 * Survives Activity recreation; process state contains IDs/positions, never reply text or
 * credentials.
 */
internal class ConversationViewModel(private val saved: SavedStateHandle) : ViewModel() {
    private val mutableState = MutableStateFlow(ConversationUiState())
    val state = mutableState.asStateFlow()
    private val viewports = LinkedHashMap<String, ChatViewportState>()
    private val replyTabs = LinkedHashMap<String, ReplyTabState>()
    private val histories = LinkedHashMap<String, ConversationArchiveReader>()
    private val intents = LinkedHashMap<String, IntentHistoryState>()
    private var persistedReplyTab =
        saved.get<String>("chatReplyTab")?.let { ReplyTabState.decode(it) }

    fun history(route: String): ConversationArchiveReader =
        histories.getOrPut(route) { ConversationArchiveReader(readPrompts = true) }

    fun intentHistory(route: String): IntentHistoryState =
        intents.getOrPut(route) { IntentHistoryState().also { histories[route] = it.reader } }

    fun archiveChanged(base: String, id: String, archive: JSONObject) {
        for ((route, reader) in histories) if (route.startsWith("$base/")) {
            reader.push(id, archive)
            intents[route]?.let { state -> if (state.page != null) state.page = reader.cached() }
        }
    }

    fun activate(route: String): ChatViewportState {
        if (mutableState.value.route == route) return mutableState.value.viewport
        val viewport =
            viewports[route] ?: ChatViewportCodec.restore(saved.get<String>("chatViewport"), route)
        mutableState.value = ConversationUiState(route, viewport)
        return viewport
    }

    fun remember(route: String, viewport: ChatViewportState) {
        val immutable = viewport.copy(expanded = viewport.expanded.toSet())
        viewports.remove(route)
        viewports[route] = immutable
        // Every visited subsession keeps its reading position. These records
        // contain only coordinates/IDs, not transcripts or prompt text.
        if (mutableState.value.route == route) {
            mutableState.update { it.copy(viewport = immutable) }
            saved["chatViewport"] = ChatViewportCodec.save(route, immutable)
        }
    }

    fun presentReply(
        reply: OpenCodeQuestion.Reply?,
        locked: Boolean,
        promptToggle: Boolean,
        writingPrompt: Boolean,
    ) {
        val projection =
            reply?.let { QuestionReplyProjection.from(it, locked, promptToggle, writingPrompt) }
        mutableState.update { it.copy(reply = projection) }
        if (projection != null) {
            val selection =
                ReplyTabState(mutableState.value.route, projection.version, projection.index)
            replyTabs.remove(selection.route)
            replyTabs[selection.route] = selection
            if (replyTabs.size > 8) replyTabs.remove(replyTabs.keys.first())
            if (persistedReplyTab != selection) {
                persistedReplyTab = selection
                saved["chatReplyTab"] = selection.encode()
            }
        }
    }

    fun restoredReplyIndex(version: String, choices: Int): Int? {
        val route = mutableState.value.route
        val selection =
            replyTabs[route] ?: persistedReplyTab?.takeIf { it.route == route } ?: return null
        return if (selection.version == version) selection.index.coerceIn(0, choices) else null
    }

    fun clear() {
        viewports.clear()
        histories.clear()
        intents.clear()
        replyTabs.clear()
        persistedReplyTab = null
        mutableState.value = ConversationUiState()
        saved.remove<String>("chatViewport")
        saved.remove<String>("chatReplyTab")
    }

    private data class ReplyTabState(val route: String, val version: String, val index: Int) {
        fun encode(): String =
            JSONObject().put("route", route).put("version", version).put("index", index).toString()

        companion object {
            fun decode(encoded: String): ReplyTabState? =
                try {
                    val value = JSONObject(encoded)
                    ReplyTabState(
                        value.getString("route"),
                        value.getString("version"),
                        value.getInt("index"),
                    )
                } catch (_: org.json.JSONException) {
                    null
                }
        }
    }
}

internal object ChatViewportCodec {
    fun save(route: String, viewport: ChatViewportState): String =
        JSONObject()
            .put("route", route)
            .put("anchor", viewport.anchor)
            .put("offset", viewport.offset)
            .put("following", viewport.following)
            .put("scrollY", viewport.scrollY)
            .put("expanded", org.json.JSONArray(viewport.expanded))
            .toString()

    fun restore(encoded: String?, route: String): ChatViewportState {
        return try {
            val value = encoded?.let(::JSONObject) ?: return ChatViewportState()
            if (value.optString("route") != route) return ChatViewportState()
            val expanded = value.optJSONArray("expanded")
            ChatViewportState(
                anchor = if (value.isNull("anchor")) null else value.getString("anchor"),
                offset = value.optInt("offset"),
                following = value.optBoolean("following", true),
                scrollY = value.optInt("scrollY").coerceAtLeast(0),
                expanded =
                    if (expanded == null) emptySet()
                    else (0 until expanded.length()).map { expanded.getString(it) }.toSet(),
            )
        } catch (_: org.json.JSONException) {
            ChatViewportState()
        }
    }
}
