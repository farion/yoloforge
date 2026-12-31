package dev.yoloforge.mobile

class RunnerIssue(operation: String, message: String, retrying: Boolean?) {
    val detail = "$operation: $message"
    internal val delivery =
        retrying != false &&
            (operation.startsWith("Result delivery ") ||
                operation.startsWith("Command ") &&
                    message.startsWith(
                        "Uploading snapshot bundle for command ${operation.removePrefix("Command ")}: "
                    ))
    internal val read =
        retrying != false &&
            (message == "OpenCode read transport unavailable" ||
                message.endsWith(": OpenCode read transport unavailable"))
    private val retry =
        retrying
            ?: (delivery ||
                read ||
                operation.startsWith("Command ") ||
                when (operation) {
                    "Original input cleanup",
                    "Agent session deletion",
                    "Direct cleanup",
                    "Input file cleanup",
                    "Session archive import",
                    "Runner maintenance" -> true
                    else -> false
                })
    val color = if (retry) FactoryColors.AMBER else FactoryColors.RED

    internal fun line() =
        RunnerWorkLine(
            if (retry) "Automatischer Wiederholungsversuch folgt. · $detail"
            else "Fehlerhaft · $detail",
            color,
        )
}

data class RunnerWorkLine(
    val text: String,
    val color: Int = FactoryColors.TEXT,
    val details: String? = null,
)

data class RunnerWork(val entries: List<RunnerWorkLine>) {
    constructor(message: String) : this(listOf(RunnerWorkLine(message)))

    val lines
        get() = entries.map { it.text }

    companion object {
        const val OPENCODE_READ_NOTICE =
            "Der Runner kann gerade keine Session-Daten von OpenCode abrufen und versucht es automatisch erneut."
        const val RESULT_DELIVERY_PENDING = "Ergebnisübertragung ausstehend"
        const val RESULT_DELIVERY_NOTICE =
            "Ergebnis lokal gespeichert. Die Übertragung an die Factory wird automatisch erneut versucht. Andere Aufträge können weiterlaufen."

        fun project(issues: List<RunnerIssue>, tasks: List<String>): RunnerWork {
            val reads = mutableListOf<String>()
            val deliveries = mutableListOf<String>()
            val entries = mutableListOf<RunnerWorkLine>()
            for (issue in issues) when {
                issue.delivery -> deliveries.add(issue.detail)
                issue.read -> reads.add(issue.detail)
                else -> entries.add(issue.line())
            }
            if (deliveries.isNotEmpty())
                entries.add(
                    0,
                    RunnerWorkLine(
                        "$RESULT_DELIVERY_PENDING\n$RESULT_DELIVERY_NOTICE",
                        FactoryColors.AMBER,
                        deliveries.joinToString("\n"),
                    ),
                )
            if (reads.isNotEmpty())
                entries.add(
                    0,
                    RunnerWorkLine(
                        OPENCODE_READ_NOTICE,
                        FactoryColors.AMBER,
                        reads.joinToString("\n"),
                    ),
                )
            for (task in tasks) entries.add(RunnerWorkLine(task))
            return if (entries.isEmpty()) RunnerWork("Keine laufenden Tätigkeiten.")
            else RunnerWork(entries)
        }
    }
}

fun runnerWorkLabel(
    kind: String,
    role: String,
    project: String,
    intent: String,
    title: String,
): String {
    val label =
        when (kind) {
            "run_agent" ->
                when (role) {
                    "merger",
                    "approved-publication" -> "Integrator"
                    "orchestrator",
                    "orchestrator-question",
                    "orchestrator-memory" -> "Orchestrator"
                    "memorizer" -> "Memorizer"
                    "supervisor" -> "Supervisor"
                    "reviewer" -> "Reviewer"
                    "implementer" -> "Implementierung"
                    "direct" -> "Chat"
                    "release-agent" -> "Projekt-Engineer"
                    else -> "OpenCode"
                }

            "prepare_workspace" -> "Workspace wird vorbereitet"
            "checkpoint",
            "review_checkpoint" -> "Arbeitsstand wird gespeichert"
            "integrate_review" -> "Review wird integriert"
            "target_git" -> "Zielbranch wird abgeglichen"
            else -> kind
        }
    return listOf(label, project, intent, title).filterNot(TextPolicy::blank).joinToString(" · ")
}
