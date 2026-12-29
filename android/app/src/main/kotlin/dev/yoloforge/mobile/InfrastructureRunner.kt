package dev.yoloforge.mobile

import org.json.JSONObject

internal data class RunnerProblem(val message: String, val color: Int)
internal data class RunnerCard(
    val address: String, val versions: String, val type: String,
    val sync: String, val syncColor: Int, val problems: List<RunnerProblem>, val resources: List<String>,
    val starting: Boolean = false,
) {
    val problemSummary: String get() = when (problems.size) {
        0 -> "Probleme: keine"
        1 -> "1 Problem"
        else -> "${problems.size} Probleme"
    }
    val problemColor: Int get() = when {
        problems.isEmpty() -> FactoryStyle.MUTED
        problems.any { it.color == FactoryStyle.RED } -> FactoryStyle.RED
        else -> FactoryStyle.AMBER
    }
    fun facts(): List<String> = listOf(address, versions, type, sync) +
        problems.map { it.message } + resources
}

internal fun Infrastructure.projectRunner(runner: JSONObject, activity: Infrastructure.Activity?, online: Boolean): Infrastructure.Node {
        val observed = runner.optLong("last_seen_unix_ms")
        val connection: String = IntentFlow.Companion.field(runner, "connection")
        val fresh = online && "online" == connection
        val starting = online && runner.optBoolean("starting")
        val startupError = IntentFlow.Companion.field(runner,"startup_error")
        val color =
            if (startupError.isNotEmpty()) FactoryStyle.RED else if (starting) FactoryStyle.BLUE else if (fresh) FactoryStyle.GREEN else FactoryStyle.MUTED
        val status =
            if (startupError.isNotEmpty()) "Start fehlgeschlagen: $startupError"
            else if (starting) "Runner wird gestartet …" else if (fresh) "Online" else "Offline"
        val opencode = runner.optJSONObject("opencode")
        val runtimeVersion: String = IntentFlow.Companion.field(opencode, "version")
        val releasing = runner.optBoolean("release_running")
        val syncing = syncing(runner)
        val work: MutableList<String> = ArrayList<String>()
        if (releasing) work.add("Release läuft")
        if (activity != null && activity.hasCommands()) work.add(activity.text())
        var headerActivity = java.lang.String.join(" · ", work)
        if (!headerActivity.isEmpty() && !fresh) headerActivity += " (letzter Stand)"
        val (syncText,syncColor)=runnerSync(runner,fresh)
        val card=RunnerCard(address(runner,fresh),
            version(IntentFlow.Companion.field(runner,"version"),-1) + " · OpenCode " + runtimeVersion.ifEmpty { "—" },
            RunnerRole.label(runner),syncText,syncColor,runnerProblems(runner),
            resourceFacts(emptyList(),runner.optJSONObject("resources"),fresh),starting)
        return Infrastructure.Node(
            Infrastructure.Kind.RUNNER,
            runner.optString("name", "Runner"),
            RunnerRole.icon(runner),
            status,
            color,
            if (fresh && "unsupported" == IntentFlow.Companion.field(
                    opencode,
                    "status"
                )
            ) FactoryStyle.AMBER else color,
            card.facts(),
            observed,
            fresh && (releasing || syncing || activity != null && activity.active > 0),
            IntentFlow.Companion.field(runner, "id"),
            headerActivity,
            card
        )
    }


internal fun Infrastructure.runnerDiagnostics(runner: JSONObject): List<String> = buildList {
        IntentFlow.Companion.field(runner.optJSONObject("resources"), "workspace_error")
            .takeIf { it.isNotEmpty() }?.let { add(it) }
        for (issue in IntentFlow.Companion.records(runner.optJSONArray("issues")))
            add(IntentFlow.Companion.field(issue, "operation") + ": " + IntentFlow.Companion.field(issue, "message"))
    }

internal fun Infrastructure.runnerProblems(runner: JSONObject): List<RunnerProblem> = buildList {
    IntentFlow.Companion.field(runner.optJSONObject("resources"),"workspace_error")
        .takeIf { it.isNotEmpty() }?.let { add(RunnerProblem(it,FactoryStyle.RED)) }
    for (issue in IntentFlow.Companion.records(runner.optJSONArray("issues")))
        add(RunnerProblem(IntentFlow.Companion.field(issue,"operation") + ": " + IntentFlow.Companion.field(issue,"message"),
            if (automaticallyRetried(issue)) FactoryStyle.AMBER else FactoryStyle.RED))
    val runtime=when (IntentFlow.Companion.field(runner.optJSONObject("opencode"),"status")) {
        "unavailable" -> "OpenCode: nicht erreichbar"
        "unsupported" -> "OpenCode: Version nicht unterstützt"
        "not_configured" -> "OpenCode: nicht eingerichtet"
        else -> ""
    }
    if (runtime.isNotEmpty()) add(RunnerProblem(runtime,FactoryStyle.AMBER))
}

internal fun Infrastructure.runnerSync(runner: JSONObject,online: Boolean): Pair<String,Int> {
    val sync=runner.optJSONObject("project_sync") ?: return when {
        online && syncing(runner) -> "Sync läuft" to FactoryStyle.BLUE
        else -> "Sync-Status unbekannt" to FactoryStyle.MUTED
    }
    if (sync.optInt("projects")==0) return "Keine Sync-Projekte" to FactoryStyle.MUTED
    if (sync.optInt("behind")==0) return if (online) "Sync aktuell" to FactoryStyle.GREEN
        else "Sync zuletzt aktuell" to FactoryStyle.MUTED
    val count=sync.optInt("behind")
    val behind=if (count==1) "1 Projekt hinterher" else "$count Projekte hinterher"
    if (!online) return behind to FactoryStyle.MUTED
    val blocked=sync.optInt("blocked")>0
    return when {
        sync.optBoolean("syncing") -> (behind + if (blocked) " · Sync blockiert · Andere Syncs laufen" else " · Sync läuft") to FactoryStyle.BLUE
        blocked -> "$behind · Sync blockiert" to FactoryStyle.AMBER
        else -> behind to FactoryStyle.AMBER
    }
}
