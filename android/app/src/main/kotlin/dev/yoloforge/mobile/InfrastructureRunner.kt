package dev.yoloforge.mobile

import org.json.JSONObject

internal fun JSONObject.runnerAvailability(online: Boolean) =
    RunnerAvailability(
        online && IntentFlow.field(this, "connection") == "online",
        online && optBoolean("starting"),
        IntentFlow.field(this, "startup_error"),
    )

internal fun Infrastructure.runner(
    runner: JSONObject,
    online: Boolean,
    activity: RunnerActivity? = null,
): Infrastructure.Node {
    val observed = runner.optLong("last_seen_unix_ms")
    val availability = runner.runnerAvailability(online)
    val fresh = availability.fresh
    val opencode = runner.optJSONObject("opencode")
    val runtimeVersion: String = IntentFlow.field(opencode, "version")
    val releasing = runner.optBoolean("release_running")
    val syncing = syncing(runner)
    val work: MutableList<String> = ArrayList<String>()
    if (releasing) work.add("Release läuft")
    if (activity != null && activity.hasCommands()) work.add(activity.text())
    var headerActivity = work.joinToString(" · ")
    if (headerActivity.isNotEmpty() && !fresh) headerActivity += " (letzter Stand)"
    val sync = runner.optJSONObject("project_sync")
    val (syncText, syncColor) =
        infrastructureRunnerSync(
            sync?.optInt("projects"),
            sync?.optInt("behind") ?: 0,
            sync?.optInt("blocked") ?: 0,
            sync?.optBoolean("syncing") == true,
            fresh,
        )
    val card =
        RunnerCard(
            address(runner, fresh),
            infrastructureRunnerVersions(IntentFlow.field(runner, "version"), runtimeVersion),
            RunnerRole.label(runner),
            syncText,
            syncColor,
            runnerProblems(runner),
            resourceFacts(emptyList(), runner.optJSONObject("resources"), fresh),
            availability.starting,
        )
    return Infrastructure.Node(
        Infrastructure.Kind.RUNNER,
        runner.optString("name", "Runner"),
        RunnerRole.icon(runner),
        availability.status,
        availability.color,
        if (fresh && "unsupported" == IntentFlow.field(opencode, "status")) FactoryStyle.AMBER
        else availability.color,
        emptyList(),
        observed,
        fresh && (releasing || syncing || activity != null && activity.active > 0),
        IntentFlow.field(runner, "id"),
        headerActivity,
        card,
    )
}

internal fun Infrastructure.runnerProblems(runner: JSONObject): List<RunnerProblem> = buildList {
    IntentFlow.field(runner.optJSONObject("resources"), "workspace_error")
        .takeIf { it.isNotEmpty() }
        ?.let { add(RunnerProblem(it, FactoryStyle.RED)) }
    for (issue in runnerIssues(runner)) add(RunnerProblem(issue.detail, issue.color))
    val runtime =
        when (IntentFlow.field(runner.optJSONObject("opencode"), "status")) {
            "unavailable" -> "OpenCode: nicht erreichbar"
            "unsupported" -> "OpenCode: Version nicht unterstützt"
            "not_configured" -> "OpenCode: nicht eingerichtet"
            else -> ""
        }
    if (runtime.isNotEmpty()) add(RunnerProblem(runtime, FactoryStyle.AMBER))
}

internal fun runnerIssues(runner: JSONObject): List<RunnerIssue> =
    IntentFlow.records(runner.optJSONArray("issues")).map { issue ->
        RunnerIssue(
            IntentFlow.field(issue, "operation"),
            IntentFlow.field(issue, "message"),
            if (issue.isNull("retrying")) null else issue.optBoolean("retrying"),
        )
    }
