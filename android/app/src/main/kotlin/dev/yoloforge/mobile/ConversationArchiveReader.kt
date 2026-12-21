package dev.yoloforge.mobile

import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap
import dev.yoloforge.mobile.ConversationArchiveTransport.Window
import dev.yoloforge.mobile.ConversationArchiveTransport.checkCancelled
import dev.yoloforge.mobile.ConversationArchiveTransport.delta
import dev.yoloforge.mobile.ConversationArchiveTransport.emptyArchive
import dev.yoloforge.mobile.ConversationArchiveTransport.endpoint
import dev.yoloforge.mobile.ConversationArchiveTransport.excerpt
import dev.yoloforge.mobile.ConversationArchiveTransport.latest
import dev.yoloforge.mobile.ConversationArchiveTransport.messages
import dev.yoloforge.mobile.ConversationHistory.Message
import dev.yoloforge.mobile.ConversationHistory.Page

/** Mutable archive cursors are confined to the serial read lane, not the screen. */
internal class ConversationArchiveReader(readPrompts: Boolean) {
    private val promptDetails = if (readPrompts) ConversationPromptDetails() else null
    // The serial reader writes windows; the UI also reads final-scan completion.
    private val cache = ConcurrentHashMap<String, Window>()
    private val emptyWindowExcerpts = HashMap<String, List<Message>>()
    private var sources: List<String> = emptyList()
    private var liveSource = ""
    private var liveTail: List<Message> = emptyList()

    fun finalScanComplete(source: String): Boolean = cache[source]?.complete == true

    fun read(client: Api, sources: List<String>, force: Boolean, active: String, multiRun: Boolean): Page {
        this.sources = sources.toList()
        if (liveSource != active && liveSource !in sources) liveTail = emptyList()
        var failure: Exception? = null
        var needRecent = true
        var additionalRuns = 4
        for (i in sources.lastIndex downTo 0) {
            checkCancelled()
            val id = sources[i]
            val previous = cache[id]
            try {
                when {
                    previous == null -> if (needRecent || multiRun && additionalRuns-- > 0) remember(client, id, latest(client, id))
                    force || !previous.complete -> remember(
                        client, id,
                        when {
                            force && emptyArchive(previous) -> latest(client, id)
                            previous.sequence < 0 -> excerpt(client, id)
                            else -> delta(client, id, previous)
                        },
                    )
                    emptyArchive(previous) && id !in emptyWindowExcerpts -> remember(client, id, previous)
                }
            } catch (cancelled: InterruptedException) {
                throw cancelled
            } catch (error: Exception) {
                failure = error
            }
            val window = cache[id]
            if (window != null && (visibleMessages(id, window).isNotEmpty() || window.before > 0)) needRecent = false
        }
        val current = cache[active]
        if (active.isNotEmpty() && active in sources &&
            (current == null || !current.complete && current.sequence >= 0 && !emptyArchive(current))
        ) {
            checkCancelled()
            try {
                val sample = excerpt(client, active).messages
                if (active != liveSource || !sameExcerpt(sample, liveTail)) liveTail = sample
                liveSource = active
            } catch (error: Exception) {
                checkCancelled()
                if (error !is Api.HttpFailure || error.status != 404) {
                    android.util.Log.w("YoloForge", "OpenCode live sample read failed", error)
                }
            }
        }
        val sampled = cache[liveSource]
        if (sampled != null && (sampled.complete || emptyArchive(sampled))) liveTail = emptyList()
        if (failure != null && cache.isEmpty() && liveTail.isEmpty()) throw failure
        return page(client, failure == null)
    }

    private fun remember(client: Api, id: String, window: Window) {
        cache[id] = window
        if (emptyArchive(window)) {
            val sample = try {
                excerpt(client, id).messages
            } catch (failure: Api.HttpFailure) {
                if (failure.status != 404) throw failure
                emptyList()
            }
            val previous = emptyWindowExcerpts[id]
            if (previous == null || !sameExcerpt(sample, previous)) emptyWindowExcerpts[id] = sample
        } else {
            emptyWindowExcerpts.remove(id)
        }
    }

    private fun visibleMessages(id: String, window: Window): List<Message> = emptyWindowExcerpts[id] ?: window.messages

    fun older(client: Api): Page {
        val target = olderTarget() ?: return page(client, false)
        checkCancelled()
        val (id, before) = target
        if (before == 0L) {
            remember(client, id, latest(client, id))
        } else {
            val previous = requireNotNull(cache[id])
            val reply = client.request("GET", "${endpoint(id)}&before=$before", null)
            val next = reply.optLong("next_before")
            check(next >= 0 && next < before) { "Conversation cursor did not advance" }
            cache[id] = Window(
                previous.sequence, next, previous.complete,
                ConversationHistory.orderedWindow(listOf(messages(id, reply), previous.messages)),
            )
        }
        return page(client, false)
    }

    private fun olderTarget(): Pair<String, Long>? {
        for (i in sources.lastIndex downTo 0) {
            val id = sources[i]
            val window = cache[id] ?: return if (i == sources.lastIndex) null else id to 0L
            if (window.before > 0) return id to window.before
        }
        return null
    }

    private fun page(client: Api, readSucceeded: Boolean): Page {
        val batches = sources.mapNotNull { id -> cache[id]?.let { visibleMessages(id, it) } }
        val rows = ConversationHistory.ordered(batches)
        if (liveTail.isNotEmpty() && liveSource in sources) {
            val ids = rows.mapIndexed { index, row -> row.value().optString("id") to index }.toMap()
            var start = liveTail.size
            while (start > 0 && liveTail[start - 1].value().optString("id") !in ids) start--
            if (start > 0) {
                val sample = liveTail[start - 1]
                val index = requireNotNull(ids[sample.value().optString("id")])
                val row = rows[index]
                if (ConversationOrdering.extendsPlainAssistantText(row.value(), sample.value())) {
                    rows[index] = Message(row.source(), sample.value(), row.sequence(), row.position(), row.capturedMs())
                }
            }
            rows.addAll(liveTail.subList(start, liveTail.size))
        }
        val hasOlder = olderTarget() != null
        return Page(
            rows, hasOlder, readSucceeded && sources.isNotEmpty() && !hasOlder && rows.isEmpty(),
            promptDetails?.read(client, sources, rows) ?: emptyMap(),
        )
    }

    private fun sameExcerpt(left: List<Message>, right: List<Message>): Boolean =
        left.size == right.size && left.indices.all { left[it].value().toString() == right[it].value().toString() }
}
