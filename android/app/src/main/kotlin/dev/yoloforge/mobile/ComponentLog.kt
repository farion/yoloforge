package dev.yoloforge.mobile

import java.io.Writer
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.ArrayDeque
import java.util.Collections
import java.util.Locale
import java.util.TreeSet
import java.util.UUID
import org.json.JSONObject

/** Factory history for the current sign-in and persistent local app diagnostics. */
internal class ComponentLog {
    typealias Entry = ComponentLogEntry

    typealias Source = ComponentLogSource

    data class Export(
        val rows: List<Entry>,
        val names: Map<String, String>,
        val anonymized: Boolean,
    ) {
        fun fileName() = if (anonymized) "yoloforge-log-anonymized.txt" else "yoloforge-log.txt"

        fun writeTo(out: Writer) {
            val line: (Entry) -> String =
                if (anonymized) ComponentLogProjection::anonymousLine
                else {
                    val formatTime = timeFormatter(ZoneId.systemDefault())
                    fun(row: Entry) =
                        ComponentLogProjection.rawLine(row, names[row.source], formatTime)
                }
            for (row in rows) {
                out.write(line(row))
                out.write('\n'.code)
            }
        }
    }

    private val sequences = HashSet<Long>()
    private val events = TreeSet(ComponentLogProjection.newestFirst)
    private val eventsBySource = HashMap<String, TreeSet<Entry>>()
    private val runners = HashMap<String, String>()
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
            eventsBySource
                .getOrPut(row.source) { TreeSet(ComponentLogProjection.newestFirst) }
                .add(row)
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
        return cachedSources
            ?: ComponentLogProjection.sources(runners, eventsBySource.keys).also {
                cachedSources = it
            }
    }

    fun entries(): List<Entry> {
        cachedEntries?.let { if (selected == cachedSelection) return it }
        val rows: List<Entry>
        if (selected == ALL || selected == GUI) {
            val local = ArrayList(gui).apply { sortWith(ComponentLogProjection.newestFirst) }
            if (selected == ALL) {
                val server = serverRows ?: ArrayList(events).also { serverRows = it }
                rows = ComponentLogProjection.merge(server, local)
            } else rows = local
        } else rows = eventsBySource[selected]?.let { ArrayList(it) } ?: ArrayList()
        cachedSelection = selected
        return Collections.unmodifiableList(rows).also { cachedEntries = it }
    }

    fun export(anonymized: Boolean): Export {
        val names = if (anonymized) emptyMap() else sources().associate { it.key to it.label }
        return Export(entries(), Collections.unmodifiableMap(names), anonymized)
    }

    companion object {
        const val ALL = ComponentLogProjection.ALL
        const val GUI = ComponentLogProjection.GUI
        const val FACTORY = ComponentLogProjection.FACTORY
        const val LOCAL_LIMIT = 2000
        private val TIME = DateTimeFormatter.ofPattern("dd.MM.uuuu HH:mm:ss", Locale.ROOT)

        fun timeFormatter(zone: ZoneId): (Long) -> String = { millis ->
            TIME.format(Instant.ofEpochMilli(millis).atZone(zone))
        }

        private fun entry(event: JSONObject, sequence: Long): Entry {
            val payload = event.optJSONObject("payload")
            return ComponentLogProjection.event(
                event.optLong("created_unix_ms"),
                sequence,
                IntentFlow.field(event, "kind"),
                IntentFlow.field(payload, "state"),
                IntentFlow.field(payload, "kind"),
                IntentFlow.field(IntentFlow.child(payload, "agent_progress"), "phase"),
                IntentFlow.field(event, "aggregate_id"),
            ) {
                try {
                    UUID.fromString(IntentFlow.field(payload, "runner_id")).toString()
                } catch (_: IllegalArgumentException) {
                    null
                }
            }
        }
    }
}
