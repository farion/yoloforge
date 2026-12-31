package dev.yoloforge.mobile

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class ConversationUiState(
    val route: String = "",
    val viewport: ChatViewportState = ChatViewportState(),
    val reply: QuestionReplyUiState? = null,
)

/** Retains per-route UI state. Only positions and IDs reach the persistence callbacks. */
class ConversationState(
    savedViewport: String?,
    savedReplyTab: String?,
    private val persistViewport: (String?) -> Unit,
    private val persistReplyTab: (String?) -> Unit,
) {
    private val mutableState = MutableStateFlow(ConversationUiState())
    val state = mutableState.asStateFlow()
    private val viewports = mutableMapOf<String, ChatViewportState>()
    private val replyTabs = LinkedHashMap<String, ReplyTabState>()
    private var persistedViewport = savedViewport
    private var persistedReplyTab = savedReplyTab?.let(ReplyTabState::decode)

    fun activate(route: String): ChatViewportState {
        if (state.value.route == route) return state.value.viewport
        val viewport = viewports[route] ?: ChatViewportCodec.restore(persistedViewport, route)
        mutableState.value = ConversationUiState(route, viewport)
        return viewport
    }

    fun remember(route: String, viewport: ChatViewportState) {
        val snapshot = viewport.copy(expanded = viewport.expanded.toSet())
        viewports[route] = snapshot
        if (state.value.route == route) {
            mutableState.update { it.copy(viewport = snapshot) }
            val encoded = ChatViewportCodec.save(route, snapshot)
            persistedViewport = encoded
            persistViewport(encoded)
        }
    }

    fun presentReply(projection: QuestionReplyUiState?) {
        mutableState.update { it.copy(reply = projection) }
        if (projection == null) return
        val selection = ReplyTabState(state.value.route, projection.version, projection.index)
        replyTabs.remove(selection.route)
        replyTabs[selection.route] = selection
        if (replyTabs.size > 8) replyTabs.remove(replyTabs.keys.first())
        if (persistedReplyTab != selection) {
            persistedReplyTab = selection
            persistReplyTab(selection.encode())
        }
    }

    fun restoredReplyIndex(version: String, choices: Int): Int? {
        val route = state.value.route
        val selection =
            replyTabs[route] ?: persistedReplyTab?.takeIf { it.route == route } ?: return null
        return if (selection.version == version) selection.index.coerceIn(0, choices) else null
    }

    fun clear() {
        viewports.clear()
        replyTabs.clear()
        persistedViewport = null
        persistedReplyTab = null
        mutableState.value = ConversationUiState()
        persistViewport(null)
        persistReplyTab(null)
    }
}
