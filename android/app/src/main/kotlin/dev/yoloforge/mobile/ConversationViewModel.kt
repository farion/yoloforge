package dev.yoloforge.mobile

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import org.json.JSONObject

/**
 * Survives Activity recreation; process state contains IDs/positions, never reply text or
 * credentials.
 */
internal class ConversationViewModel(private val saved: SavedStateHandle) : ViewModel() {
    private val conversation =
        ConversationState(
            savedViewport = saved[VIEWPORT],
            savedReplyTab = saved[REPLY_TAB],
            persistViewport = { persist(VIEWPORT, it) },
            persistReplyTab = { persist(REPLY_TAB, it) },
        )
    val state = conversation.state
    private val histories = LinkedHashMap<String, ConversationArchiveReader>()
    private val intents = LinkedHashMap<String, IntentHistoryState>()

    fun history(route: String): ConversationArchiveReader =
        histories.getOrPut(route) { ConversationArchiveReader(readPrompts = true, unified = true) }

    fun intentHistory(route: String): IntentHistoryState =
        intents.getOrPut(route) { IntentHistoryState().also { histories[route] = it.reader } }

    fun release(reader: ConversationArchiveReader, intent: IntentHistoryState?) {
        histories.values.remove(intent?.reader ?: reader)
        if (intent != null) intents.values.remove(intent)
    }

    fun archiveChanged(base: String, id: String, archive: JSONObject) {
        for ((route, reader) in histories) if (route.startsWith("$base/")) {
            val intent = intents[route]
            if (intent == null) reader.push(id, archive) else intent.archiveChanged(id, archive)
        }
    }

    fun activate(route: String): ChatViewportState = conversation.activate(route)

    fun remember(route: String, viewport: ChatViewportState) =
        conversation.remember(route, viewport)

    fun presentReply(
        reply: OpenCodeQuestion.Reply?,
        locked: Boolean,
        promptToggle: Boolean,
        writingPrompt: Boolean,
    ) {
        val projection =
            reply?.let { QuestionReplyProjection.from(it, locked, promptToggle, writingPrompt) }
        conversation.presentReply(projection)
    }

    fun restoredReplyIndex(version: String, choices: Int): Int? =
        conversation.restoredReplyIndex(version, choices)

    fun clear() {
        histories.clear()
        intents.clear()
        conversation.clear()
    }

    private fun persist(key: String, value: String?) {
        if (value == null) saved.remove<String>(key) else saved[key] = value
    }

    private companion object {
        const val VIEWPORT = "chatViewport"
        const val REPLY_TAB = "chatReplyTab"
    }
}
