package dev.yoloforge.mobile

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.util.StringJoiner
import java.util.function.Function
import java.util.function.IntPredicate
import java.util.function.Predicate
import java.util.function.ToIntFunction
import java.util.function.ToLongFunction
import java.util.stream.Collectors
import dev.yoloforge.mobile.IntentFlow.Companion
import dev.yoloforge.mobile.IntentFlow.PhaseStatus
import dev.yoloforge.mobile.IntentFlow.PhaseTab
import dev.yoloforge.mobile.IntentFlow.RunChoice
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.IntentFlow.Companion.agent
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.contains
import dev.yoloforge.mobile.IntentFlow.Companion.discussion
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.lifecycle
import dev.yoloforge.mobile.IntentFlow.Companion.live
import dev.yoloforge.mobile.IntentFlow.Companion.mergerStage
import dev.yoloforge.mobile.IntentFlow.Companion.orchestratorRole
import dev.yoloforge.mobile.IntentFlow.Companion.permits
import dev.yoloforge.mobile.IntentFlow.Companion.phase
import dev.yoloforge.mobile.IntentFlow.Companion.publicationBlocked
import dev.yoloforge.mobile.IntentFlow.Companion.readOnly
import dev.yoloforge.mobile.IntentFlow.Companion.records
import dev.yoloforge.mobile.IntentFlow.Companion.reviewerStage
import dev.yoloforge.mobile.IntentFlow.Companion.role
import dev.yoloforge.mobile.IntentFlow.Companion.root
import dev.yoloforge.mobile.IntentFlow.Companion.runRole
import dev.yoloforge.mobile.IntentFlow.Companion.sessionStage
import dev.yoloforge.mobile.IntentFlow.Companion.spec
import dev.yoloforge.mobile.IntentFlow.Companion.state

internal fun IntentFlow.projectCommand(ticket: JSONObject?): JSONObject? {
    val assigned = find("commands", field(ticket, "execution_command"))
    if (assigned != null) return assigned
    val commands = list("commands")
    for (i in commands.indices.reversed()) if (sameStream(
            commands.get(i),
            ticket
        )
    ) return commands.get(i)
    return null
}

internal fun IntentFlow.projectSameStream(command: JSONObject?, ticket: JSONObject?): Boolean {
    val stream = find("streams", field(command, "stream_id"))
    return stream != null && field(ticket, "project_id") == field(stream, "project_id")
            && contains(stream.optJSONArray("ticket_ids"), field(ticket, "id"))
}

internal fun IntentFlow.projectSessionRuns(root: String): MutableList<JSONObject> {
    val runs = list("commands")
    runs.removeIf { c: JSONObject? -> !agent(c) || root != root(c) }
    runs.sortWith(Comparator.comparingLong<JSONObject>(ToLongFunction { c: JSONObject? ->
        c!!.optLong(
            "created_unix_ms"
        )
    }))
    return runs
}

internal fun IntentFlow.projectLatestRun(root: String): JSONObject? {
    val runs = sessionRuns(root)
    return if (runs.isEmpty()) null else runs.get(runs.size - 1)
}

internal fun IntentFlow.projectIdle(root: String): Boolean {
    return !promptBlocked(root) && sessionRuns(root).stream()
        .noneMatch { command -> Companion.live(command) }
}

internal fun IntentFlow.projectSessionIntent(root: String): JSONObject? {
    for (ticket in list("tickets")) if (root == root(command(ticket))) return ticket
    for (ticket in list("tickets")) if (permits(ticket, "implementation_prompt")
        && !root.isEmpty() && root == root(currentRun(ticket))
    ) return ticket
    return null
}

internal fun IntentFlow.projectRouting(ticket: JSONObject?): JSONObject? {
    val run = find(
        "commands",
        field(snapshot.optJSONObject("intent_routing_commands"), field(ticket, "id"))
    )
    return if (run != null && field(ticket, "project_id") == field(
            find(
                "streams",
                field(run, "stream_id")
            ), "project_id"
        )
    ) run else null
}

internal fun IntentFlow.projectRuns(ticket: JSONObject?): MutableList<JSONObject> {
    val routing = routing(ticket)
    val context = snapshot.optJSONObject("_intent_context")
    val owned: MutableSet<String> = HashSet<String>()
    if (context != null && field(ticket, "id") == field(
            child(context, "intent"),
            "id"
        )
    ) for (run in records(context.optJSONArray("commands"))) owned.add(field(run, "id"))
    val runs: MutableList<JSONObject> = ArrayList<JSONObject>()
    for (run in list("commands")) if (agent(run) && (run === routing || owned.contains(
            field(
                run,
                "id"
            )
        )
                || field(run, "id") == field(ticket, "execution_command")
                || field(ticket, "id") == field(spec(run), "review_of")
                || mutableListOf<String>("Implementer", "Integrator", "Git Merge").contains(
            runRole(run)
        ) && sameStream(run, ticket))
    ) runs.add(run)
    runs.sortWith(Comparator.comparingLong<JSONObject>(ToLongFunction { run: JSONObject? ->
        run!!.optLong(
            "created_unix_ms"
        )
    }).thenComparing<String>(Function { run: JSONObject? -> field(run, "id") }))
    return runs
}

internal fun IntentFlow.projectRunChoices(ticket: JSONObject?): MutableList<RunChoice> {
    val sessions: MutableMap<String, JSONObject> = LinkedHashMap<String, JSONObject>()
    for (run in runs(ticket)) {
        val key = if (discussion(run))
            "discussion:" + root(run)
        else
            if (sessionStage(run))
                "implementation:" + root(run)
            else
                if (reviewerStage(run)) "reviewer:" + root(run) else field(run, "id")
        // Keep the first chronological slot, but open its latest conversation turn.
        sessions.put(key, run)
    }
    val attempts: MutableMap<String, Int> = HashMap<String, Int>()
    val choices: MutableList<RunChoice> = ArrayList<RunChoice>()
    for (run in sessions.values) {
        val stage: String = runRole(run)
        val label =
            if (discussion(run)) "Diskussion" else if (sessionStage(run)) "Implementierung" else if (reviewerStage(
                    run
                ) || "Git Merge" == stage
            ) stage else ((if (mergerStage(run)) "Integrator Versuch " else stage + " · Versuch ")
                    + attempts.merge(
                stage,
                1
            ) { a, b -> a + b })
        choices.add(RunChoice(run, label))
    }
    return choices
}

internal fun IntentFlow.projectHeaderActivity(
    ticket: JSONObject,
    online: Boolean,
    turnEnded: Predicate<JSONObject>
): PhaseStatus {
    var run = currentRun(ticket)
    if (!online) return PhaseStatus.IDLE
    val workflowActive = state(ticket).pillStatus == "working"
    if (run == null) return if (workflowActive) PhaseStatus.WORKING else PhaseStatus.IDLE
    // A finished routing run is not the current agent once execution is assigned.
    if (orchestratorRole(role(run)) && !live(run)) {
        val assigned = find("commands", field(ticket, "execution_command"))
        if (agent(assigned)) run = assigned
    }
    val phase: RunPhase = RunPhase.Companion.of(run)
    val current = run
    val activity = phaseTabs(ticket).stream()
        .filter { tab: dev.yoloforge.mobile.IntentFlow.PhaseTab -> tab.phase == phase }
        .findFirst()
        .map<dev.yoloforge.mobile.IntentFlow.PhaseStatus?>(java.util.function.Function { tab: dev.yoloforge.mobile.IntentFlow.PhaseTab ->
            val shown: dev.yoloforge.mobile.IntentFlow.RunChoice? = tab.shown(current)
            phaseStatus(ticket, tab, if (shown == null) null else shown.run, online, turnEnded)
        })
        .orElse(dev.yoloforge.mobile.IntentFlow.PhaseStatus.IDLE)!!
    // Completing one phase cannot complete the owning Intent workflow.
    return if (workflowActive && activity in listOf(
            PhaseStatus.FINISHED, PhaseStatus.APPROVED, PhaseStatus.IDLE
        )) PhaseStatus.WORKING else activity
}

internal fun IntentFlow.projectPhaseStatus(
    ticket: JSONObject?,
    tab: PhaseTab,
    shown: JSONObject?,
    online: Boolean,
    turnEnded: Predicate<JSONObject>
): PhaseStatus {
    val intentState = ticket?.takeIf { field(it, "status").isNotEmpty() }?.let { state(it) }
    val currentPhase = when (intentState?.column) {
        "Orchestrator" -> tab.phase == RunPhase.ORCHESTRATOR
        "Implementer" -> tab.phase == RunPhase.IMPLEMENTER
        "Validation" -> tab.phase == RunPhase.REVIEW || tab.phase == RunPhase.MERGER
        else -> false
    }
    if (currentPhase && intentState?.pillStatus == "technical") return when (tab.phase) {
        RunPhase.MERGER -> PhaseStatus.WAITING_INTEGRATION
        RunPhase.REVIEW -> PhaseStatus.WAITING_REVIEW
        else -> PhaseStatus.QUEUED
    }
    val state: String = field(shown, "state")
    val status = sessionStatus(shown)
    val implementer = tab.phase == RunPhase.IMPLEMENTER
    if (implementer && ("Braucht Antwort" == status || "accepted" == state
                && "waiting_input" == phase(shown) && questions(shown).isEmpty()
                && "Wird fortgesetzt" == status)
    ) return PhaseStatus.QUESTION
    var context: JSONObject? = child(snapshot, "_intent_context")
    if (field(ticket, "id") != field(child(context, "intent"), "id")) context = null
    if (tab.phase == RunPhase.MERGER) {
        // Intent state takes precedence over separately polled integration data.
        val intentStatus =
            if (field(ticket, "status").isEmpty()) null else when (state(ticket)) {
                IntentState.TargetMainConfirmed, IntentState.WaitingAcceptance -> PhaseStatus.ACCEPTANCE
                IntentState.Accepted, IntentState.Done -> PhaseStatus.FINISHED
                IntentState.IntegrationQueued -> PhaseStatus.WAITING_INTEGRATION
                IntentState.IntegrationRetry, IntentState.IntegrationAgentMerge, IntentState.IntegrationCheckoutBlocked, IntentState.IntegrationCheckoutResume, IntentState.TargetMainPending -> if (online) PhaseStatus.WORKING else PhaseStatus.IDLE
                IntentState.MergerExhausted, IntentState.LegacyFactoryConfirmed -> PhaseStatus.QUESTION
                IntentState.Cancelled -> PhaseStatus.IDLE
                else -> null
            }
        if (intentStatus != null) return intentStatus
        val progress: JSONObject? = child(child(context, "integration"), "progress")
        if (progress != null) {
            if ("integrated" == field(progress, "status")) return PhaseStatus.FINISHED
            if (online && progress.optBoolean("working")) return PhaseStatus.WORKING
            if (!field(progress, "blocker").isEmpty()) return PhaseStatus.BLOCKED
            return PhaseStatus.WAITING_INTEGRATION
        }
    }
    if (shown == null) return PhaseStatus.IDLE
    if (online && implementer && "accepted" == state && !runnerOffline(shown) && !mutableListOf<String>(
            "Pausiert",
            "OpenCode-Turn pausiert"
        ).contains(status)
    ) {
        val shared: String = field(sessionState(shown), "kind")
        if (!shared.isEmpty()) return when (shared) {
            "needs_input" -> PhaseStatus.QUESTION
            "delivering", "waiting_turn", "retry" -> PhaseStatus.WAITING_RUNNER
            "failed" -> PhaseStatus.FAILED
            "idle" -> PhaseStatus.IDLE
            "paused" -> PhaseStatus.PAUSED
            else -> PhaseStatus.WORKING
        }
    }
    if (online && tab.attempts!!.stream().map<JSONObject>({ choice -> choice.run })
            .anyMatch { c: JSONObject? ->
                working(c)
                        && ("finalizing" == phase(c) || !turnEnded.test(c!!))
            }
    ) return PhaseStatus.WORKING
    if (tab.phase == RunPhase.REVIEW) {
        val outcomes: JSONObject? = child(context, "review_outcomes")
        return when (field(outcomes, field(shown, "id"))) {
            "approved" -> PhaseStatus.APPROVED
            "not_approved" -> PhaseStatus.NOT_APPROVED
            else -> if ("failed" == state) PhaseStatus.FAILED else if ("succeeded" == state && reviewerStage(
                    shown
                )
            ) PhaseStatus.WAITING_REVIEW else PhaseStatus.IDLE
        }
    }
    if (publicationBlocked(shown) && !snapshotSaveFailed(shown)) return PhaseStatus.BLOCKED
    if ("succeeded" == state) return PhaseStatus.FINISHED
    if ("failed" == state) return PhaseStatus.FAILED
    if (implementer) {
        if (mutableListOf<String>(
                "Pausiert",
                "OpenCode-Turn pausiert"
            ).contains(status) || "interrupted" == phase(shown)
        ) return PhaseStatus.PAUSED
        if (runnerOffline(shown)) return PhaseStatus.WAITING_RUNNER
        if ("pending" == state) return PhaseStatus.QUEUED
    }
    return PhaseStatus.IDLE
}

internal fun IntentFlow.projectPhaseTabs(ticket: JSONObject?): MutableList<PhaseTab> {
    val choices = runChoices(ticket)
    val tabs: MutableList<PhaseTab> = ArrayList<PhaseTab>()
    for (phase in RunPhase.entries) {
        val attempts: MutableList<RunChoice> = choices.stream()
            .filter { choice: RunChoice? -> RunPhase.Companion.of(choice!!.run) == phase }
            .collect(Collectors.toList())
        tabs.add(PhaseTab(phase, attempts))
    }
    return tabs
}

internal fun IntentFlow.projectIntegrationTab(ticket: JSONObject?): PhaseTab? {
    return phaseTabs(ticket).stream()
        .filter { tab: PhaseTab? -> tab!!.phase == RunPhase.MERGER && !tab.attempts!!.isEmpty() }
        .findFirst().orElse(null)
}

internal fun IntentFlow.projectHasIntegration(ticket: JSONObject?): Boolean {
    val context: JSONObject? = child(snapshot, "_intent_context")
    return ticket != null && (integrationTab(ticket) != null || field(ticket, "id") == field(
        child(context, "intent"),
        "id"
    )
            && child(context, "integration") != null)
}

internal fun IntentFlow.projectPublicationSource(command: JSONObject?): JSONObject? {
    var command = command
    val stream: String = field(command, "stream_id")
    val seen: MutableSet<String> = HashSet<String>()
    while (command != null && seen.add(field(command, "id"))) {
        val prompt: String = field(spec(command), "prompt")
        val parent: String?
        if ("merger" == role(command)) {
            val line = prompt.split("\n".toRegex(), limit = 2).toTypedArray()[0]
            if (line.startsWith("factory_direct_merge=")) parent =
                line.substring("factory_direct_merge=".length)
            else if (line.startsWith("factory_merge_parent=")) parent =
                line.substring("factory_merge_parent=".length)
            else return null
        } else if ("approved-publication" == role(command)) parent = prompt
        else return if (agent(command) && !readOnly(command)) command else null
        command = find("commands", parent)
        if (stream != field(command, "stream_id")) return null
    }
    return null
}

internal fun IntentFlow.projectOverviewActivityRun(ticket: JSONObject): JSONObject? {
    if (permits(ticket, "accept")) return null
    val activity = overviewIntegrationActivity(ticket)
    if (activity != null) return find("commands", field(activity, "command"))
    return currentRun(ticket)
}

internal fun IntentFlow.overviewIntegrationActivity(ticket: JSONObject): JSONObject? =
    child(child(snapshot, "intent_integration_activity"), field(ticket, "id"))

internal fun IntentFlow.projectOverviewGitCommands(ticket: JSONObject): List<String> {
    val activity = overviewIntegrationActivity(ticket) ?: return emptyList()
    if (field(activity, "command").isNotEmpty() || permits(ticket, "accept")) return emptyList()
    val commands = activity.optJSONArray("git_commands") ?: return emptyList()
    return (0 until commands.length()).map { commands.optString(it) }
        .filter { it.isNotBlank() }.takeLast(3)
}

internal fun IntentFlow.projectCurrentRun(ticket: JSONObject?): JSONObject? {
    if (state(ticket) == IntentState.Draft) return null
    val status: String = lifecycle(ticket)
    if ("validating" == status) {
        val runs = runs(ticket)
        for (i in runs.indices.reversed()) {
            val c = runs.get(i)
            if ("reviewer" == role(c) && live(c)) return c
        }
    }
    val route = routing(ticket)
    if (agent(route) && !mutableListOf<String>(
            "done",
            "cancelled"
        ).contains(status)
    ) return route
    val command = command(ticket)
    if (mutableListOf<String>(
            "backlog",
            "ready"
        ).contains(status) && ticket!!.isNull("execution_command") && ticket.isNull("requested_session")
    ) return route
    if (agent(command) && "merger" == role(command) && !mutableListOf<String>(
            "done",
            "cancelled"
        ).contains(status) && !field(
            spec(command),
            "prompt"
        ).startsWith("factory_direct_merge=")
    ) return command
    val source = publicationSource(command)
    if (source != null) return source
    if (agent(command)) return command
    if (agent(route)) return route
    val related = runs(ticket)
    return if (related.isEmpty()) null else related.get(related.size - 1)
}

internal fun IntentFlow.projectRunner(command: JSONObject?): JSONObject? {
    return find("runners", field(command, "runner_id"))
}

internal fun IntentFlow.projectCardRunnerId(ticket: JSONObject?, assigned: JSONObject?): String {
    val selected: String = field(ticket, "requested_runner")
    // Naming/MCP analysis may run elsewhere; it does not choose placement.
    if ("Orchestrator" == state(ticket).column && !selected.isEmpty()) return selected
    var actual: String = field(assigned, "runner_id")
    if (actual.isEmpty()) actual =
        field(find("streams", field(assigned, "stream_id")), "runner_id")
    return if (actual.isEmpty()) selected else actual
}

internal fun IntentFlow.projectRunnerOffline(command: JSONObject?): Boolean {
    return live(command) && "unreachable" == field(runner(command), "connection")
}

internal fun IntentFlow.projectWorking(c: JSONObject?): Boolean {
    return "accepted" == field(c, "state") && "online" == field(runner(c), "connection")
            && (phase(c).isEmpty() || mutableListOf<String>(
        "starting",
        "running",
        "finalizing"
    ).contains(phase(c)))
            && mutableListOf<String>(
        "In Bearbeitung",
        "Wird gestartet",
        "Wird abgeschlossen"
    ).contains(sessionStatus(c))
}
