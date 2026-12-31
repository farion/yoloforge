package dev.yoloforge.mobile

import java.io.Writer
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.ArrayDeque
import java.util.Collections
import java.util.Locale
import java.util.RandomAccess
import java.util.TreeMap
import java.util.TreeSet
import java.util.UUID
import org.json.JSONObject

/** Factory history for the current sign-in and persistent local app diagnostics. */
internal class ComponentLog {
    data class Source(val key: String, val label: String) {
        override fun toString() = label
    }

    data class Entry(
        val time: Long,
        val source: String,
        val message: String,
        val sequence: Long,
        val category: String,
    )

    data class Export(
        val rows: List<Entry>,
        val names: Map<String, String>,
        val anonymized: Boolean,
    ) {
        fun fileName() = if (anonymized) "yoloforge-log-anonymized.txt" else "yoloforge-log.txt"

        fun writeTo(out: Writer) {
            val zone = ZoneId.systemDefault()
            for (row in rows) {
                if (anonymized) {
                    val component =
                        when (row.source) {
                            GUI -> GUI
                            FACTORY -> FACTORY
                            else -> "Runner"
                        }
                    out.write("[$component]  ${row.category}")
                } else out.write(rawLine(row, names[row.source], zone))
                out.write('\n'.code)
            }
        }
    }

    private val sequences = HashSet<Long>()
    private val events = TreeSet(NEWEST)
    private val eventsBySource = TreeMap<String, TreeSet<Entry>>()
    private val runners = TreeMap<String, String>()
    private val gui = ArrayDeque<Entry>()
    private var initialized = false
    var before = 0L
        private set

    private var latest = 0L
    private var guiSequence = 0L
    private var persistGui: (Entry) -> Unit = {}
    private var cachedSources: List<Source>? = null
    private var serverRows: List<Entry>? = null
    private var cachedEntries: List<Entry>? = null
    private var cachedSelection: String? = null
    var selected: String = ALL

    constructor()

    constructor(persist: (Entry) -> Unit) {
        persistGui = persist
    }

    constructor(previous: ComponentLog) {
        gui.addAll(previous.gui)
        guiSequence = previous.guiSequence
        persistGui = previous.persistGui
    }

    fun latestPath() = if (initialized) "/v1/events?after=$latest" else "/v1/events/history"

    fun accept(result: JSONObject, history: Boolean): Boolean {
        val next = if (history) result.optLong("next_before") else before
        var changed = !initialized || next != before
        before = next
        initialized = true
        for (event in IntentFlow.records(result.optJSONArray("events"))) {
            val sequence = event.optLong("sequence")
            if (sequence <= 0 || !sequences.add(sequence)) continue
            val row = entry(event, sequence)
            events.add(row)
            serverRows = null
            if (!eventsBySource.containsKey(row.source)) cachedSources = null
            eventsBySource.getOrPut(row.source) { TreeSet(NEWEST) }.add(row)
            if (cachedSelection == ALL || row.source == cachedSelection) cachedEntries = null
            latest = maxOf(latest, sequence)
            changed = true
        }
        return changed
    }

    fun observeRunners(snapshot: JSONObject?): Boolean {
        if (snapshot == null) return false
        var changed = false
        for (runner in IntentFlow.records(snapshot.optJSONArray("runners"))) {
            val id = IntentFlow.field(runner, "id")
            val name = IntentFlow.field(runner, "name")
            if (id.isNotEmpty() && name.isNotEmpty()) {
                val old = runners.put(id, name)
                changed = changed or (old != name)
            }
        }
        if (changed) cachedSources = null
        return changed
    }

    fun gui(message: String, vararg secrets: String?) {
        while (gui.size >= LOCAL_LIMIT) gui.removeLast()
        val row =
            Entry(
                System.currentTimeMillis(),
                GUI,
                AppLogPrivacy.clean(message, secrets.filterNotNull()),
                ++guiSequence,
                "log.message",
            )
        gui.addFirst(row)
        persistGui(row)
        if (cachedSelection == ALL || cachedSelection == GUI) cachedEntries = null
    }

    /** Restore once after startup; newer messages may already have arrived while disk was read. */
    fun restoreGui(rows: List<Entry>) {
        for (row in rows.asReversed()) {
            if (gui.size >= LOCAL_LIMIT) break
            gui.addLast(row)
        }
        if (cachedSelection == ALL || cachedSelection == GUI) cachedEntries = null
    }

    fun sources(): List<Source> {
        cachedSources?.let {
            return it
        }
        val ids = TreeMap(runners)
        for (source in eventsBySource.keys) if (source.startsWith(RUNNER)) {
            val id = source.substring(RUNNER.length)
            ids.putIfAbsent(id, id)
        }
        val values =
            arrayListOf(Source(ALL, "Alle Komponenten"), Source(GUI, GUI), Source(FACTORY, FACTORY))
        ids.forEach { (id, name) -> values.add(Source(RUNNER + id, "Runner · $name")) }
        return Collections.unmodifiableList(values).also { cachedSources = it }
    }

    fun entries(): List<Entry> {
        cachedEntries?.let { if (selected == cachedSelection) return it }
        val rows: List<Entry>
        if (selected == ALL || selected == GUI) {
            val local = ArrayList(gui).apply { sortWith(NEWEST) }
            if (selected == ALL) {
                val server = serverRows ?: ArrayList(events).also { serverRows = it }
                rows = MergedRows(server, local)
            } else rows = local
        } else rows = eventsBySource[selected]?.let { ArrayList(it) } ?: ArrayList()
        cachedSelection = selected
        return Collections.unmodifiableList(rows).also { cachedEntries = it }
    }

    fun export(anonymized: Boolean): Export {
        val names = TreeMap<String, String>()
        if (!anonymized) for (source in sources()) names[source.key] = source.label
        return Export(entries(), Collections.unmodifiableMap(names), anonymized)
    }

    /** GUI-only updates never copy the full server history on the UI thread. */
    private class MergedRows(private val server: List<Entry>, private val local: List<Entry>) :
        AbstractList<Entry>(), RandomAccess {
        private val positions =
            IntArray(local.size) { index -> indexOf(server, local[index]).inv() + index }
        override val size
            get() = server.size + local.size

        override fun get(index: Int): Entry {
            val position = positions.binarySearch(index)
            return if (position >= 0) local[position] else server[index - position.inv()]
        }
    }

    companion object {
        const val ALL = ""
        const val GUI = "GUI"
        const val FACTORY = "Factory"
        const val LOCAL_LIMIT = 2000
        private const val RUNNER = "runner:"
        private val TIME = DateTimeFormatter.ofPattern("dd.MM.uuuu HH:mm:ss", Locale.ROOT)
        private val NEWEST =
            compareByDescending<Entry> { it.time }
                .thenBy { it.source != GUI }
                .thenByDescending { it.sequence }

        fun rawLine(row: Entry, sourceName: String?, zone: ZoneId): String {
            val stamp =
                if (row.time == 0L) "—"
                else TIME.format(Instant.ofEpochMilli(row.time).atZone(zone))
            return "$stamp  [$sourceName]  ${row.message}"
        }

        fun indexOf(rows: List<Entry>, entry: Entry) = Collections.binarySearch(rows, entry, NEWEST)

        private fun entry(event: JSONObject, sequence: Long): Entry {
            val payload = event.optJSONObject("payload")
            val kind = IntentFlow.field(event, "kind")
            val state = IntentFlow.field(payload, "state")
            var source = FACTORY
            var description = kind
            if (kind == "command.created") description = "Auftrag eingeplant"
            else if (kind == "command.updated") {
                description =
                    when (state) {
                        "accepted" -> "Auftrag angenommen"
                        "succeeded" -> "Auftrag abgeschlossen"
                        "failed" -> "Auftrag fehlgeschlagen"
                        else -> kind
                    }
                if (description != kind)
                    try {
                        source = RUNNER + UUID.fromString(IntentFlow.field(payload, "runner_id"))
                    } catch (_: IllegalArgumentException) {}
            }
            val parts = arrayListOf(description)
            val command = IntentFlow.field(payload, "kind")
            val phase = IntentFlow.field(IntentFlow.child(payload, "agent_progress"), "phase")
            if (kind.startsWith("command.") && command.isNotEmpty()) parts.add(command)
            if (phase.isNotEmpty()) parts.add(phase)
            parts.add(IntentFlow.field(event, "aggregate_id"))
            return Entry(
                event.optLong("created_unix_ms"),
                source,
                parts.joinToString(" · "),
                sequence,
                anonymousEvent(kind, state),
            )
        }

        // Keep in sync with the desktop projection. Never export arbitrary event fields.
        private fun anonymousEvent(kind: String, state: String): String =
            when (kind) {
                "command.updated" ->
                    when (state) {
                        "accepted" -> "command.accepted"
                        "succeeded" -> "command.succeeded"
                        "failed" -> "command.failed"
                        else -> "command.updated"
                    }
                "command.created",
                "project.created",
                "project.updated",
                "project.sync",
                "ticket.created",
                "ticket.updated",
                "question.created",
                "question.updated" -> kind
                else -> "factory.event"
            }
    }
}
