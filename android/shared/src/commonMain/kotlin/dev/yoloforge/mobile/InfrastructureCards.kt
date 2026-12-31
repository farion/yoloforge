package dev.yoloforge.mobile

enum class InfrastructureSection(val title: String) {
    FACTORY("Factory"),
    CLIENTS("Clients"),
    RUNNERS("Runner"),
}

interface InfrastructureCardContent {
    val section: InfrastructureSection
    val title: String
    val status: String
    val color: Int
    val linkColor: Int
    val facts: List<String>
    val card: RunnerCard?
}

data class RunnerProblem(val message: String, val color: Int)

data class RunnerAvailability(val fresh: Boolean, val starting: Boolean, val startupError: String) {
    val status =
        when {
            startupError.isNotEmpty() -> "Start fehlgeschlagen: $startupError"
            starting -> "Runner wird gestartet …"
            fresh -> "Online"
            else -> "Offline"
        }
    val color =
        when {
            startupError.isNotEmpty() -> FactoryColors.RED
            starting -> FactoryColors.BLUE
            fresh -> FactoryColors.GREEN
            else -> FactoryColors.MUTED
        }
}

data class RunnerCard(
    val address: String,
    val versions: String,
    val type: String,
    val sync: String,
    val syncColor: Int,
    val problems: List<RunnerProblem>,
    val resources: List<String>,
    val starting: Boolean = false,
) {
    val problemSummary: String
        get() =
            when (problems.size) {
                0 -> "Probleme: keine"
                1 -> "1 Problem"
                else -> "${problems.size} Probleme"
            }

    val problemColor: Int
        get() =
            when {
                problems.isEmpty() -> FactoryColors.MUTED
                problems.any { it.color == FactoryColors.RED } -> FactoryColors.RED
                else -> FactoryColors.AMBER
            }

    val compactProblems: List<RunnerProblem>
        get() = buildList {
            val shown = mutableSetOf<String>()
            for (problem in problems) {
                if (
                    problem.message.startsWith("Intent-Bereinigung: ") ||
                        problem.message.startsWith("Weitere Runner-Meldungen: ")
                ) {
                    val firstLine = problem.message.lineSequence().first()
                    if (shown.add(firstLine)) add(problem.copy(message = firstLine))
                }
            }
        }

    fun facts(): List<String> = buildList {
        add(address)
        add(versions)
        add(type)
        add(sync)
        for (problem in problems) add(problem.message)
        addAll(resources)
    }
}

fun infrastructureRunnerVersions(version: String, openCodeVersion: String): String =
    infrastructureVersion(version) +
        if (openCodeVersion.isEmpty()) "" else " · OpenCode $openCodeVersion"

fun infrastructureVersion(version: String, protocol: Int = -1): String =
    (if (TextPolicy.blank(version)) "Version unbekannt"
    else if (version.startsWith("v")) version else "v$version") +
        if (protocol < 0) "" else " · Protokoll $protocol"

fun infrastructureRunnerSync(
    projects: Int?,
    behind: Int,
    blocked: Int,
    syncing: Boolean,
    online: Boolean,
): Pair<String, Int> {
    if (projects == null) return "Sync-Status unbekannt" to FactoryColors.MUTED
    if (projects == 0) return "Keine Sync-Projekte" to FactoryColors.MUTED
    if (behind == 0)
        return if (online) "Sync aktuell" to FactoryColors.GREEN
        else "Sync zuletzt aktuell" to FactoryColors.MUTED
    val backlog = if (behind == 1) "1 Projekt hinterher" else "$behind Projekte hinterher"
    if (!online) return backlog to FactoryColors.MUTED
    return when {
        syncing && blocked > 0 ->
            "$backlog · Sync blockiert · Andere Syncs laufen" to FactoryColors.BLUE
        syncing -> "$backlog · Sync läuft" to FactoryColors.BLUE
        blocked > 0 -> "$backlog · Sync blockiert" to FactoryColors.AMBER
        else -> backlog to FactoryColors.AMBER
    }
}
