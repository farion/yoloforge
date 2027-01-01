package dev.yoloforge.mobile

import dev.yoloforge.mobile.IntentFlow.Companion.ARCHIVE
import dev.yoloforge.mobile.IntentFlow.Companion.CURRENT
import dev.yoloforge.mobile.IntentFlow.Companion.DRAFT
import dev.yoloforge.mobile.IntentFlow.Companion.EXECUTION
import dev.yoloforge.mobile.IntentFlow.Companion.RESULT
import dev.yoloforge.mobile.IntentFlow.Companion.ROUTING
import dev.yoloforge.mobile.IntentFlow.Companion.VALIDATION
import dev.yoloforge.mobile.IntentFlow.Companion.agent
import dev.yoloforge.mobile.IntentFlow.Companion.analyzing
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.contains
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.indexedOverviewAttention
import dev.yoloforge.mobile.IntentFlow.Companion.intentClarification
import dev.yoloforge.mobile.IntentFlow.Companion.intentHasBlocker
import dev.yoloforge.mobile.IntentFlow.Companion.lifecycle
import dev.yoloforge.mobile.IntentFlow.Companion.live
import dev.yoloforge.mobile.IntentFlow.Companion.permits
import dev.yoloforge.mobile.IntentFlow.Companion.result
import dev.yoloforge.mobile.IntentFlow.Companion.role
import dev.yoloforge.mobile.IntentFlow.Companion.spec
import dev.yoloforge.mobile.IntentFlow.Companion.state
import dev.yoloforge.mobile.IntentFlow.Companion.visibleRoutingNote
import dev.yoloforge.mobile.IntentFlow.OverviewAttention
import java.util.stream.Collectors
import org.json.JSONObject

internal fun IntentFlow.intentClarifications(ticket: JSONObject?): MutableList<JSONObject> {
    return list("questions")
        .stream()
        .filter { q: JSONObject? -> intentClarification(q, ticket) }
        .collect(Collectors.toList())
}

internal fun IntentFlow.milestoneWorking(ticket: JSONObject?): Boolean {
    return state(ticket).milestoneWorking && waitingRunner(ticket) == null
}

internal fun IntentFlow.intentBlockerDetail(ticket: JSONObject?): String {
    if (!intentHasBlocker(ticket)) return ""
    // Do not attribute a previous failure in a reused session to this Intent.
    val command = find("commands", field(ticket, "execution_command"))
    if ("failed" == field(command, "state")) {
        val output: JSONObject? = child(command, "result")
        val summary: String = field(result(command), "summary")
        if (!TextPolicy.blank(summary)) return summary
        for (key in mutableListOf<String>("workspace_error", "checkpoint_error", "review_error")) {
            val error: String = field(output, key)
            if (!TextPolicy.blank(error)) return error
        }
        if (output != null && java.lang.Boolean.FALSE == output.opt("git_succeeded")) {
            val error: String = field(output, "git_summary")
            if (!TextPolicy.blank(error)) return error
        }
    }
    val note: String = visibleRoutingNote(ticket)
    return if (TextPolicy.blank(note)) "" else note
}

internal fun IntentFlow.statusDescription(ticket: JSONObject?): String {
    runnerWaitDescription(ticket)?.let {
        return it
    }
    implementationStartupLabel(ticket)?.let {
        return it
    }
    val status: IntentState = state(ticket)
    if (
        status.permits("answer") ||
            status.lifecycle in listOf("done", "cancelled") ||
            status in
                listOf(
                    IntentState.Draft,
                    IntentState.Ready,
                    IntentState.InProgress,
                    IntentState.DiscussionRunning,
                    IntentState.DiscussionNeedsDecision,
                    IntentState.Validating,
                    IntentState.ValidationFinalizing,
                )
    )
        return status.explanation(true)
    var detail: String = visibleRoutingNote(ticket)
    if (TextPolicy.blank(detail)) detail = intentBlockerDetail(ticket)
    if (
        TextPolicy.blank(detail) &&
            status in
                listOf(
                    IntentState.ImplementationStarting,
                    IntentState.ImplementationPreparing,
                    IntentState.ValidationStarting,
                    IntentState.DiscussionPreparing,
                )
    ) {
        val command =
            projectLiveIntentCommand(ticket)?.takeIf {
                if (status == IntentState.ValidationStarting)
                    field(spec(it), "review_of") == field(ticket, "id")
                else field(it, "id") == field(ticket, "execution_command")
            }
        val progress: JSONObject? = child(command, "agent_progress")
        if (field(progress, "phase") == "starting") {
            val summary: String = field(progress, "summary")
            if (!summary.startsWith("direct-start:")) detail = summary
        }
    }
    return TextPolicy.trim(if (TextPolicy.blank(detail)) status.explanation(true) else detail)
        .replace("\\s+".toRegex(), " ")
}

internal fun IntentFlow.bucket(ticket: JSONObject?): Int {
    val state: IntentState = state(ticket)
    if (state == IntentState.Draft) return DRAFT
    if (state.permits("accept") || ticket?.optBoolean("keep_active") == true) return CURRENT
    return if ("done" == state.lifecycle || "cancelled" == state.lifecycle) ARCHIVE else CURRENT
}

internal fun IntentFlow.intentMenuDraftCount(
    project: String?,
    online: Boolean,
    navigation: JSONObject?,
): Int {
    if (!online || project == null) return 0
    if (project == field(navigation, "project_id")) return navigation!!.optInt("drafts")
    if (supports("indexed-desktop-reads-v1")) return 0
    var drafts = 0
    for (ticket in list("tickets")) if (
        project == field(ticket, "project_id") && bucket(ticket) == DRAFT
    )
        drafts++
    return drafts
}

internal fun IntentFlow.stage(ticket: JSONObject?): Int {
    return when (state(ticket).column) {
        "Orchestrator" -> ROUTING
        "Implementer" -> EXECUTION
        "Validation" -> VALIDATION
        "Completed" -> if (permits(ticket, "accept")) RESULT else -1
        else -> -1
    }
}

internal fun IntentFlow.sortOverviewLane(stage: Int, tickets: MutableList<JSONObject>) {
    val createdOrder =
        compareBy<JSONObject> { it.optLong("created_unix_ms") }.thenBy { it.optString("id") }
    // Match the server page order so older results cannot jump ahead on refill.
    if (stage == RESULT) tickets.sortWith(createdOrder.reversed())
    else {
        tickets.sortWith(
            compareBy<JSONObject> { overviewOrder(it) }
                .thenByDescending { it.optInt("priority") }
                .then(createdOrder)
        )
    }
    if (stage == ROUTING) {
        val project = tickets.firstOrNull()?.optString("project_id")
        val policy = list("scheduler_policies").find { it.optString("project_id") == project }
        val positions =
            stringList(policy, "intent_order").withIndex().associate { it.value to it.index }
        val slots = tickets.indices.filter { queuedForOrdering(tickets[it]) }
        val waiting =
            slots.map { tickets[it] }.sortedBy { positions[it.optString("id")] ?: Int.MAX_VALUE }
        slots.zip(waiting).forEach { (index, ticket) -> tickets[index] = ticket }
    }
}

internal fun IntentFlow.overviewOrder(ticket: JSONObject): Int {
    // Same activity/attention groups as the desktop overview's Card sort key.
    val state: IntentState = state(ticket)
    val waiting =
        state.requiresAttention() && (state.permits("answer") || state.permits("implement"))
    val failure =
        !waiting &&
            state.requiresAttention() &&
            mutableListOf<String>("warning", "error").contains(state.tone())
    val run = currentRun(ticket)
    val active =
        ("Hidden" != state.column) && !waiting && !failure && "accepted" == field(run, "state")
    val analyzing: Boolean = analyzing(ticket)
    val running =
        active &&
            agent(run) &&
            mutableListOf<String>(
                    "Wird gestartet",
                    "In Bearbeitung",
                    "Wird fortgesetzt",
                    "Wird abgeschlossen",
                )
                .contains(sessionStatus(run))
    val group = if (waiting) 0 else if (failure) 1 else if (active || analyzing) 2 else 3
    return (if (running || analyzing || waiting) 0 else 4) + group
}

internal data class IntentPresentation(val state: IntentState, val label: String, val since: Long) {
    val color: Int
        get() =
            if (state.pillStatus == "technical")
                intentWaitColorAt(state, since, System.currentTimeMillis())
            else intentPillColor(state)
}

internal fun IntentFlow.presentation(ticket: JSONObject?): IntentPresentation {
    val phase = if (waitingRunner(ticket) != null) IntentState.WaitingRunner else state(ticket)
    val label =
        if (analyzing(ticket) && phase.pillStatus == "working") "Analysiere Intent"
        else phase.label(true)
    return IntentPresentation(phase, label, ticket?.optLong("state_changed_unix_ms") ?: 0L)
}

internal fun IntentFlow.status(ticket: JSONObject?) = presentation(ticket).label

internal fun IntentFlow.waitingRunner(ticket: JSONObject?): JSONObject? {
    if (state(ticket).isCandidatePhase) return null
    if (state(ticket).pillStatus !in listOf("working", "technical")) return null
    val run = projectLiveIntentCommand(ticket) ?: return null
    return runner(run)?.takeIf { field(it, "connection") == "unreachable" }
}

internal fun IntentFlow.projectLiveIntentCommand(ticket: JSONObject?): JSONObject? {
    // currentRun may intentionally show the completed source's transcript
    // while execution_command points at the live publication on another Runner.
    val execution = find("commands", field(ticket, "execution_command"))?.takeIf { live(it) }
    return execution?.takeIf {
        role(it) == "approved-publication" ||
            (role(it) == "merger" && field(spec(it), "prompt").startsWith("factory_direct_merge="))
    } ?: currentRun(ticket)?.takeIf { live(it) } ?: execution
}

internal fun IntentFlow.runnerWaitDescription(ticket: JSONObject?): String? {
    val runner = waitingRunner(ticket) ?: return null
    val next =
        when (state(ticket)) {
            IntentState.IntegrationQueued,
            IntentState.IntegrationRetry,
            IntentState.IntegrationAgentMerge,
            IntentState.IntegrationCheckoutBlocked,
            IntentState.IntegrationCheckoutResume,
            IntentState.TargetMainPending -> "Review freigegeben; Integration ausstehend."
            IntentState.SnapshotRetry -> "Ergebnissicherung ausstehend."
            else ->
                when (state(ticket).column) {
                    "Validation" -> "Review ausstehend."
                    "Orchestrator" -> "Intent-Analyse ausstehend."
                    else -> "Ausführung ausstehend."
                }
        }
    return "Wartet auf Runner „${field(runner, "name")}“ – nicht erreichbar. $next"
}

internal fun IntentFlow.overviewAttention(project: String?): OverviewAttention? {
    if (project == null || project.isEmpty()) return null
    val entry: JSONObject? = child(view?.projectPicker, project)
    if (entry != null) return indexedOverviewAttention(entry)
    val navigation: JSONObject? = view?.navigation
    if (
        navigation != null &&
            project == field(navigation, "project_id") &&
            navigation.has("overview_waiting_acceptance")
    ) {
        return indexedOverviewAttention(navigation)
    }
    var attention: OverviewAttention? = null
    for (ticket in list("tickets")) {
        if (project != field(ticket, "project_id") || stage(ticket) < 0) continue
        val candidate =
            when (state(ticket).pillStatus()) {
                "error" -> OverviewAttention.BLOCKED
                "user" ->
                    if (permits(ticket, "accept")) OverviewAttention.WAITING_ACCEPTANCE
                    else OverviewAttention.QUESTIONS

                "working" -> OverviewAttention.WORKING
                "ready" -> OverviewAttention.COMPLETED
                else ->
                    if (IntentFlow.intentColor(ticket) == FactoryStyle.BLUE)
                        OverviewAttention.WAITING_NORMAL
                    else OverviewAttention.WAITING
            }
        if (attention == null || candidate.compareTo(attention) > 0) attention = candidate
    }
    return attention
}

internal fun IntentFlow.attention(t: JSONObject?): Int {
    val state: IntentState = state(t)
    if (state.requiresAttention())
        return if (state.permits("answer") || state.permits("implement")) 0 else 1
    if (analyzing(t) || "in_progress" == state.lifecycle) return 2
    return 3
}
