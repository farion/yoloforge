package dev.yoloforge.mobile

data class ComponentLogSource(val key: String, val label: String) {
    override fun toString() = label
}

data class ComponentLogEntry(
    val time: Long,
    val source: String,
    val message: String,
    val sequence: Long,
    val category: String,
) {
    val key: String
        get() = "$source/$sequence"
}

object ComponentLogProjection {
    const val ALL = ""
    const val GUI = "GUI"
    const val FACTORY = "Factory"
    private const val RUNNER = "runner:"
    private const val ALL_LABEL = "Alle Komponenten"

    val newestFirst =
        compareByDescending<ComponentLogEntry> { it.time }
            .thenBy { it.source != GUI }
            .thenByDescending { it.sequence }

    internal fun sourceLabel(sources: List<ComponentLogSource>, selected: String) =
        sources.firstOrNull { it.key == selected }?.label ?: ALL_LABEL

    fun sources(runners: Map<String, String>, eventSources: Set<String>): List<ComponentLogSource> {
        val ids = buildSet {
            addAll(runners.keys)
            for (source in eventSources) {
                if (source.startsWith(RUNNER)) add(source.removePrefix(RUNNER))
            }
        }
        return buildList {
            add(ComponentLogSource(ALL, ALL_LABEL))
            add(ComponentLogSource(GUI, GUI))
            add(ComponentLogSource(FACTORY, FACTORY))
            for (id in ids.sorted()) add(
                ComponentLogSource(RUNNER + id, "Runner · ${runners[id] ?: id}")
            )
        }
    }

    fun event(
        time: Long,
        sequence: Long,
        kind: String,
        state: String,
        command: String,
        phase: String,
        aggregateId: String,
        runnerId: () -> String?,
    ): ComponentLogEntry {
        val description =
            when (kind) {
                "command.created" -> "Auftrag eingeplant"
                "command.updated" ->
                    when (state) {
                        "accepted" -> "Auftrag angenommen"
                        "succeeded" -> "Auftrag abgeschlossen"
                        "failed" -> "Auftrag fehlgeschlagen"
                        else -> kind
                    }
                else -> kind
            }
        val source =
            if (kind == "command.updated" && description != kind) {
                runnerId()?.let { RUNNER + it } ?: FACTORY
            } else FACTORY
        val message =
            buildList {
                    add(description)
                    if (kind.startsWith("command.") && command.isNotEmpty()) add(command)
                    if (phase.isNotEmpty()) add(phase)
                    add(aggregateId)
                }
                .joinToString(" · ")
        return ComponentLogEntry(time, source, message, sequence, anonymousEvent(kind, state))
    }

    fun rawLine(row: ComponentLogEntry, sourceName: String?, formatTime: (Long) -> String): String {
        val stamp = if (row.time == 0L) "—" else formatTime(row.time)
        return "$stamp  [$sourceName]  ${row.message}"
    }

    fun anonymousLine(row: ComponentLogEntry): String {
        val component =
            when (row.source) {
                GUI -> GUI
                FACTORY -> FACTORY
                else -> "Runner"
            }
        return "[$component]  ${row.category}"
    }

    fun merge(
        server: List<ComponentLogEntry>,
        local: List<ComponentLogEntry>,
    ): List<ComponentLogEntry> = MergedRows(server, local)

    /** GUI-only updates never copy the full server history on the UI thread. */
    private class MergedRows(
        private val server: List<ComponentLogEntry>,
        private val local: List<ComponentLogEntry>,
    ) : AbstractList<ComponentLogEntry>(), RandomAccess {
        private val positions =
            IntArray(local.size) { index ->
                server.binarySearch(local[index], newestFirst).inv() + index
            }
        override val size
            get() = server.size + local.size

        override fun get(index: Int): ComponentLogEntry {
            val position = positions.asList().binarySearch(index)
            return if (position >= 0) local[position] else server[index - position.inv()]
        }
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
