package dev.yoloforge.mobile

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
import java.util.concurrent.ConcurrentHashMap
import org.json.JSONObject

/** Mutable archive cursors are confined to the serial read lane, not the screen. */
internal class ConversationArchiveReader(
    readPrompts: Boolean = false,
    private val unified: Boolean = false,
) {
    private val promptDetails = if (readPrompts) ConversationPromptDetails() else null
    // The serial reader writes windows; the UI also reads final-scan completion.
    private val cache = ConcurrentHashMap<String, Window>()
    private val emptyWindowExcerpts = ConcurrentHashMap<String, List<Message>>()
    @Volatile private var sources: List<String> = emptyList()
    @Volatile private var liveSource = ""
    @Volatile private var liveTail: List<Message> = emptyList()
    @Volatile private var ready = false
    @Volatile private var prompts: Map<String, TranscriptPrompt.Metadata> = emptyMap()

    fun cached(): Page? = if (ready) cachedPage(true) else null

    fun push(id: String, archive: JSONObject) {
        if (id !in sources) return
        val changes = messages(id, archive)
        cache.compute(id) { _, previous ->
            Window(
                maxOf(previous?.sequence ?: 0, archive.optLong("next_after")),
                previous?.before ?: 0,
                archive.optJSONObject("status")?.optBoolean("final_scan_complete")
                    ?: (previous?.complete == true),
                ConversationOrdering.applyChanges(previous?.messages.orEmpty(), changes),
            )
        }
        emptyWindowExcerpts.remove(id)
        if (liveSource == id) liveTail = emptyList()
    }

    private fun merge(id: String, window: Window, deltaBase: Window? = null) {
        cache.compute(id) { _, pushed ->
            if (pushed == null)
                window.copy(messages = ConversationHistory.orderedWindow(listOf(window.messages)))
            else
                Window(
                    maxOf(window.sequence, pushed.sequence),
                    window.before,
                    window.complete || pushed.complete,
                    when {
                        pushed === deltaBase || window.messages === pushed.messages ->
                            window.messages
                        pushed.messages.isEmpty() ->
                            ConversationHistory.orderedWindow(listOf(window.messages))
                        window.messages.isEmpty() -> pushed.messages
                        else ->
                            ConversationHistory.orderedWindow(
                                listOf(window.messages, pushed.messages)
                            )
                    },
                )
        }
    }

    fun finalScanComplete(source: String): Boolean = cache[source]?.complete == true

    fun hasSource(id: String): Boolean = id in sources && cache.containsKey(id)

    fun document(
        client: Api,
        sources: List<String>,
        archives: JSONObject,
        commands: List<JSONObject>,
    ): Page {
        this.sources = sources.toList()
        promptDetails?.remember(commands)
        for (id in sources) {
            val archive = archives.getJSONObject(id)
            check(archive.optLong("next_before") == 0L && !archive.optBoolean("more_newer")) {
                "Incomplete Intent document"
            }
            merge(
                id,
                Window(
                    archive.getLong("next_after"),
                    0,
                    archive.optJSONObject("status")?.optBoolean("final_scan_complete") == true,
                    messages(id, archive),
                ),
            )
            emptyWindowExcerpts.remove(id)
        }
        liveTail = emptyList()
        return page(client, true)
    }

    fun read(
        client: Api,
        sources: List<String>,
        force: Boolean,
        active: String,
        multiRun: Boolean = false,
    ): Page {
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
                    previous == null ->
                        if (unified || needRecent || multiRun && additionalRuns-- > 0)
                            remember(client, id, latest(client, id))
                    force || !previous.complete ->
                        remember(
                            client,
                            id,
                            when {
                                force && emptyArchive(previous) -> latest(client, id)
                                previous.sequence < 0 -> excerpt(client, id)
                                else -> delta(client, id, previous)
                            },
                            previous.takeIf { it.sequence >= 0 && !emptyArchive(it) },
                        )
                    emptyArchive(previous) && !emptyWindowExcerpts.containsKey(id) ->
                        remember(client, id, previous)
                }
            } catch (cancelled: InterruptedException) {
                throw cancelled
            } catch (error: Exception) {
                if (unified) throw error
                failure = error
            }
            val window = cache[id]
            if (window != null && (visibleMessages(id, window).isNotEmpty() || window.before > 0))
                needRecent = false
        }
        val current = cache[active]
        if (
            active.isNotEmpty() &&
                active in sources &&
                (current == null ||
                    !current.complete && current.sequence >= 0 && !emptyArchive(current))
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
        if (unified) for (id in sources) completeWindow(client, id)
        return page(client, failure == null)
    }

    // Older servers return bounded chat windows. Collect the missing prefix before publishing;
    // sort once, and preserve live changes received during the read.
    private fun completeWindow(client: Api, id: String) {
        var before = cache.getValue(id).before
        if (before == 0L) return
        val seen = HashSet<Long>()
        val prefix = ArrayList<List<Message>>()
        while (before != 0L) {
            checkCancelled()
            check(before > 0 && seen.add(before)) { "Conversation cursor did not advance" }
            val reply = client.request("GET", "${endpoint(id)}&before=$before", null)
            prefix.add(messages(id, reply))
            before = reply.optLong("next_before")
        }
        prefix.reverse()
        cache.computeIfPresent(id) { _, latest ->
            prefix.add(latest.messages)
            latest.copy(before = 0, messages = ConversationHistory.orderedWindow(prefix))
        }
    }

    private fun remember(client: Api, id: String, window: Window, deltaBase: Window? = null) {
        merge(id, window, deltaBase)
        if (cache[id]?.let(::emptyArchive) == true) {
            val sample =
                try {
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

    private fun visibleMessages(id: String, window: Window): List<Message> =
        emptyWindowExcerpts[id] ?: window.messages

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
            check(next >= 0 && (next == 0L || next != before)) {
                "Conversation cursor did not advance"
            }
            cache[id] =
                Window(
                    previous.sequence,
                    next,
                    previous.complete,
                    ConversationHistory.orderedWindow(
                        listOf(messages(id, reply), previous.messages)
                    ),
                )
        }
        return page(client, false)
    }

    private fun olderTarget(): Pair<String, Long>? {
        if (unified) {
            for (id in sources) {
                val window = cache[id] ?: return id to 0L
                if (window.before > 0) return id to window.before
            }
            return null
        }
        for (i in sources.lastIndex downTo 0) {
            val id = sources[i]
            val window = cache[id] ?: return if (i == sources.lastIndex) null else id to 0L
            if (window.before > 0) return id to window.before
        }
        return null
    }

    private fun page(client: Api, readSucceeded: Boolean): Page {
        val page = cachedPage(readSucceeded)
        prompts = promptDetails?.read(client, sources, page.messages) ?: emptyMap()
        ready = true
        return Page(page.messages, page.hasOlder, page.confirmedEmpty, prompts)
    }

    private fun cachedPage(readSucceeded: Boolean): Page {
        // Excerpts have native page order but no archive order key/revision.
        // Merge their live suffix by identity instead of sorting their local
        // array offsets together with authoritative archive positions.
        val batches =
            sources.mapNotNull { id ->
                cache[id]?.takeIf { !emptyWindowExcerpts.containsKey(id) }?.messages
            }
        val hasOlder = olderTarget() != null
        if (batches.size == 1 && emptyWindowExcerpts.isEmpty() && liveTail.isEmpty()) {
            val rows = batches.single()
            return Page(rows, hasOlder, readSucceeded && !hasOlder && rows.isEmpty(), prompts)
        }
        val rows = ConversationHistory.ordered(batches)
        for (id in sources) emptyWindowExcerpts[id]?.let { mergeSample(rows, it) }
        if (liveTail.isNotEmpty() && liveSource in sources) {
            mergeSample(rows, liveTail)
        }
        return Page(
            rows,
            hasOlder,
            readSucceeded && sources.isNotEmpty() && !hasOlder && rows.isEmpty(),
            prompts,
        )
    }

    private fun mergeSample(rows: MutableList<Message>, sample: List<Message>) {
        val ids = rows.mapIndexed { index, row -> row.value.optString("id") to index }.toMap()
        var start = sample.size
        while (start > 0 && sample[start - 1].value.optString("id") !in ids) start--
        if (start > 0) {
            val newer = sample[start - 1]
            val index = requireNotNull(ids[newer.value.optString("id")])
            val row = rows[index]
            if (ConversationOrdering.extendsPlainAssistantText(row.value, newer.value)) {
                rows[index] =
                    Message(
                        row.source,
                        newer.value,
                        row.sequence,
                        row.position,
                        row.capturedMs,
                        row.positionRevision,
                    )
            }
        }
        var position = rows.lastOrNull()?.position ?: -1
        for (row in sample.subList(start, sample.size)) {
            if (position < Long.MAX_VALUE) position++
            // Provisional presentation slots follow the shared native anchor.
            // They never enter the archive cache or serve as paging cursors.
            rows.add(
                Message(
                    row.source,
                    row.value,
                    row.sequence,
                    position,
                    row.capturedMs,
                    row.positionRevision,
                )
            )
        }
    }

    private fun sameExcerpt(left: List<Message>, right: List<Message>): Boolean =
        left.size == right.size &&
            left.indices.all {
                ConversationOrdering.sameNativeValue(left[it].value, right[it].value)
            }
}
