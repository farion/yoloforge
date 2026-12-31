package dev.yoloforge.mobile

import dev.yoloforge.mobile.IntentFlow.Companion.agent
import dev.yoloforge.mobile.IntentFlow.Companion.answerQueued
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.contains
import dev.yoloforge.mobile.IntentFlow.Companion.directOpen
import dev.yoloforge.mobile.IntentFlow.Companion.directPromptReceived
import dev.yoloforge.mobile.IntentFlow.Companion.discussion
import dev.yoloforge.mobile.IntentFlow.Companion.discussionIntent
import dev.yoloforge.mobile.IntentFlow.Companion.factoryHandoff
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.intentColor
import dev.yoloforge.mobile.IntentFlow.Companion.phase
import dev.yoloforge.mobile.IntentFlow.Companion.promptWait
import dev.yoloforge.mobile.IntentFlow.Companion.publicationBlocked
import dev.yoloforge.mobile.IntentFlow.Companion.result
import dev.yoloforge.mobile.IntentFlow.Companion.role
import dev.yoloforge.mobile.IntentFlow.Companion.root
import dev.yoloforge.mobile.IntentFlow.Companion.runRole
import dev.yoloforge.mobile.IntentFlow.Companion.spec
import dev.yoloforge.mobile.IntentFlow.Companion.state
import dev.yoloforge.mobile.IntentFlow.DirectsAttention
import org.json.JSONObject

internal fun snapshotSaveFailed(c: JSONObject?): Boolean =
    field(c, "state") == "succeeded" &&
        role(c) in listOf("", "implementer") &&
        spec(c)?.optBoolean("defer_publication") == true &&
        publicationBlocked(c)

internal fun IntentFlow.directTitle(direct: JSONObject): String {
    if (direct.optBoolean("release_agent")) return "Projekt-Engineer"
    val root: String = field(direct, "root_command_id")
    if (root.isEmpty()) return "Chat"
    val title =
        TextPolicy.trim(
            field(snapshot.optJSONObject("session_titles"), "ses_factory_" + root.replace("-", ""))
        )
    return if (title.isEmpty() || title == "Factory " + root) "Chat" else title
}

internal fun IntentFlow.directCaption(direct: JSONObject): String {
    val title = directTitle(direct)
    val reference = field(direct, "reference")
    return if (direct.optBoolean("release_agent") || reference.isBlank()) title
    else "$title: $reference"
}

internal fun IntentFlow.sessionStatus(c: JSONObject?): String {
    return sessionStatus(c, spec(c) != null && spec(c)!!.optBoolean("discussion"))
}

internal fun IntentFlow.conversationStatus(run: JSONObject?, ticket: JSONObject?): String {
    val intent = conversationIntent(run, ticket)
    return if (intent == null) sessionStatus(run) else status(intent)
}

internal fun IntentFlow.conversationColor(run: JSONObject?, ticket: JSONObject?): Int {
    val intent = conversationIntent(run, ticket)
    return if (intent == null) pillColor(sessionStatus(run)) else intentColor(intent)
}

internal fun IntentFlow.conversationIntent(run: JSONObject?, ticket: JSONObject?): JSONObject? {
    // Sessions can be opened from the session list without an explicit Intent.
    var ticket = ticket
    if (ticket == null && discussion(run)) {
        val owner = sessionIntent(root(run))
        if (discussionIntent(owner)) ticket = owner
    }
    if (run != null && discussionIntent(ticket) && (root(run) != root(command(ticket)))) return null
    return ticket
}

internal fun IntentFlow.directPromptQueue(direct: JSONObject?): Boolean {
    return directOpen(direct) &&
        supports(
            if (direct!!.optBoolean("release_agent")) "engineer-prompt-queue-v1"
            else "direct-prompt-queue-v1"
        )
}

internal fun IntentFlow.directsAttention(
    project: String?,
    online: Boolean,
    navigation: JSONObject?,
): DirectsAttention {
    if (!online || project == null) return DirectsAttention.IDLE
    val indexed = supports("indexed-desktop-reads-v1")
    if (indexed || navigation != null) {
        if (project != field(navigation, "project_id")) return DirectsAttention.IDLE
        // Older navigation responses only contain counts. Full snapshots
        // still carry the chat status; indexed pages cannot summarize it.
        if (indexed || !field(navigation, "directs_attention").isEmpty()) {
            return when (field(navigation, "directs_attention")) {
                "working" -> DirectsAttention.WORKING
                "needs_input" -> DirectsAttention.NEEDS_INPUT
                "working_needs_input" -> DirectsAttention.WORKING_NEEDS_INPUT
                else -> DirectsAttention.IDLE
            }
        }
    }
    var working = false
    var needsInput = false
    for (direct in list("directs")) {
        if (
            (project != field(direct, "project_id")) ||
                !directOpen(direct) ||
                direct.optBoolean("release_agent")
        )
            continue
        val status =
            directActivity(
                direct,
                find("commands", field(direct, "current_command_id")),
                true,
                false,
            )
        needsInput = needsInput or (status.color() == FactoryStyle.PURPLE)
        working = working or status.working
    }
    return if (working)
        (if (needsInput) DirectsAttention.WORKING_NEEDS_INPUT else DirectsAttention.WORKING)
    else (if (needsInput) DirectsAttention.NEEDS_INPUT else DirectsAttention.IDLE)
}

internal fun IntentFlow.directsMenuCount(
    project: String?,
    online: Boolean,
    navigation: JSONObject?,
): Int {
    if (project == null || directsAttention(project, online, navigation).icon != 0) return 0
    if (supports("indexed-desktop-reads-v1"))
        return if (project == field(navigation, "project_id"))
            navigation!!.optInt("directs_open", 0)
        else 0
    var count = 0
    for (direct in list("directs")) if (
        project == field(direct, "project_id") &&
            directOpen(direct) &&
            !direct.optBoolean("release_agent")
    )
        count++
    return count
}

private fun IntentFlow.runnerFeedback(run: JSONObject?, direct: JSONObject? = null): String {
    val id = field(run, "runner_id").ifBlank { field(child(direct, "selection"), "runner_id") }
    val label = "Wartet auf Runner-Rückmeldung"
    return if (id.isBlank()) label else "$label: ${runnerName(id) ?: id}"
}

internal fun IntentFlow.directActivity(
    direct: JSONObject,
    run: JSONObject?,
    online: Boolean,
    sending: Boolean,
): DirectActivity {
    if (!online) return DirectActivity("Keine Verbindung zur Factory.", false)
    if ("archived" == field(direct, "state")) return DirectActivity("Archiviert", false)
    if (sending) return DirectActivity("Wird gesendet …", true)
    val id = field(direct, "current_command_id").ifEmpty { field(run, "id") }
    if (direct.optBoolean("decision_pending")) return inputActivity(id, decision = true)
    val queueWait = child(direct, "queue_wait")
    val preparationFailed = direct.optBoolean("preparation_failed")
    if (queueWait != null) {
        val current = child(child(snapshot, "session_states"), id)
        queuedActivity(
                field(queueWait, "kind"),
                field(queueWait, "detail"),
                preparationFailed,
                current?.optString("kind"),
                field(current, "detail"),
            ) {
                inputActivity(id)
            }
            ?.let {
                return it
            }
    }
    if (preparationFailed && run == null) return DirectActivity("Fehlgeschlagen", false, true)
    if (field(direct, "current_command_id").isEmpty()) return DirectActivity("Neuer Chat", false)
    val state: String = field(run, "state")
    if (run == null) {
        val runner = find("runners", field(child(direct, "selection"), "runner_id"))
        if ("unreachable" == field(runner, "connection"))
            return DirectActivity(runnerFeedback(run, direct), false)
        return DirectActivity("Antwort wird vorbereitet …", true)
    }
    var failure: String = field(child(run, "result"), "workspace_error")
    if (TextPolicy.blank(failure) && "failed" == field(result(run), "phase"))
        failure = field(result(run), "summary")
    if (!TextPolicy.blank(failure)) return DirectActivity(failure, false, true)
    if (preparationFailed) return DirectActivity("Fehlgeschlagen", false, true)
    val shared = interactiveActivity(run)
    if (shared != null)
        return if (shared.working && runnerOffline(run))
            DirectActivity(runnerFeedback(run, direct), false)
        else shared
    if (
        state == "pending" &&
            find("projects", field(direct, "project_id"))?.optBoolean("paused") == true
    )
        return DirectActivity("Projekt pausiert", false)
    val retrySummary: String = field(child(run, "agent_progress"), "summary")
    if (
        "accepted" == state &&
            "unknown" == phase(run) &&
            retrySummary.startsWith("Project Engineer:")
    )
        return DirectActivity(retrySummary, false, true)
    val status = sessionStatus(run)
    if ("Braucht Antwort" == status) return inputActivity(id)
    if ("Fehlgeschlagen" == status) return DirectActivity(status, false)
    if (runnerOffline(run)) return DirectActivity(runnerFeedback(run, direct), false)
    when (status) {
        "Wartet auf Start",
        "Fertig",
        "Wird gestartet",
        "In Bearbeitung",
        "Wird fortgesetzt",
        "Wird abgeschlossen" -> Unit
        else -> return DirectActivity(status, false)
    }
    if ("pending" == state) {
        val summary: String = field(child(run, "agent_progress"), "summary")
        if (summary.startsWith("direct-start:runner_wait:"))
            return DirectActivity(summary.substring("direct-start:runner_wait:".length), false)
        return DirectActivity("Antwort wird vorbereitet …", true)
    }
    if ("prepare_workspace" == field(run, "kind") && "succeeded" == state)
        return DirectActivity("Antwort wird vorbereitet …", true)
    if ("accepted" == state && "waiting_input" == phase(run)) return inputActivity(id)
    if ("succeeded" == state || "succeeded" == phase(run)) return DirectActivity("Fertig", false)
    val promptWait: DirectActivity? = if ("accepted" == state) promptWait(run) else null
    if (promptWait != null) return promptWait
    val step: String? =
        if ("accepted" == state && "starting" == phase(run))
            directStartupLabel(field(child(run, "agent_progress"), "summary"))
        else null
    return DirectActivity(
        if (step != null) step
        else if (directPromptReceived(run)) "Antwort entsteht …" else "Antwort wird vorbereitet …",
        true,
    )
}

private fun IntentFlow.inputActivity(id: String, decision: Boolean = false): DirectActivity {
    var question = false
    if (id.isNotEmpty())
        for (row in list("questions")) {
            if (id != field(row, "command_id") || factoryHandoff(row)) continue
            when (field(row, "state")) {
                "pending",
                "rejected" -> question = true
                else -> continue
            }
            if (field(child(row, "external"), "kind") == "permission")
                return DirectActivity("Freigabe erforderlich", false)
        }
    return DirectActivity(
        if (decision && !question) "Bereit" else "Deine Antwort erforderlich",
        false,
    )
}

internal fun IntentFlow.sessionState(run: JSONObject?): JSONObject? {
    return if (run == null) null else child(child(snapshot, "session_states"), field(run, "id"))
}

internal fun IntentFlow.interactiveActivity(run: JSONObject?): DirectActivity? {
    val state = sessionState(run)
    if ("preparing" == field(state, "kind") && "starting" == phase(run)) {
        val label: String? = directStartupLabel(field(child(run, "agent_progress"), "summary"))
        if (label != null) return DirectActivity(label, true)
    }
    return interactiveActivity(field(state, "kind"), field(state, "detail")) {
        inputActivity(field(run, "id"))
    }
}

internal fun IntentFlow.implementationStartupLabel(ticket: JSONObject?): String? {
    val status: IntentState = state(ticket)
    when (status) {
        IntentState.ImplementationPreparing,
        IntentState.ImplementationStarting,
        IntentState.InProgress -> Unit
        else -> return null
    }
    val run = find("commands", field(ticket, "execution_command"))
    val workspace =
        "prepare_workspace" == field(run, "kind") && status == IntentState.ImplementationPreparing
    if (
        !workspace &&
            (!agent(run) ||
                discussion(run) ||
                role(run).let { it.isNotEmpty() && it != "implementer" })
    )
        return null
    val base = sessionStatus(run)
    if ("pending" == field(run, "state") && "Wartet auf Start" == base) return "Warte auf Runner"
    if (
        ("accepted" != field(run, "state")) ||
            ("starting" != phase(run)) ||
            ("Wird gestartet" != base)
    )
        return null
    return directStartupLabel(field(child(run, "agent_progress"), "summary"))
}

private val interactiveRoles = setOf("direct", "release-agent")

internal fun IntentFlow.sessionStatus(c: JSONObject?, discussion: Boolean): String {
    for (closed in list("session_closures")) if (root(c) == field(closed, "root_command_id"))
        return "Session geschlossen"
    for (stopped in list("runtime_terminations")) if (
        field(c, "id") == field(stopped, "command_id")
    )
        return when (field(stopped, "state")) {
            "stopped" -> "Runtime beendet"
            "requested" -> "Beendigung angefordert"
            else -> "Wartet auf Runner-Stopp"
        }
    for (control in list("controls")) if (field(c, "stream_id") == field(control, "stream_id")) {
        val pause =
            when (field(control, "state")) {
                "held_before_execution",
                "frozen" -> "Pausiert"
                "session_interrupted" -> "OpenCode-Turn pausiert"
                "requested" -> "Pause angefordert – wartet auf Runner"
                "interrupt_unverified" -> "Wartet auf Runner-Stopp"
                "resume_requested" -> "Fortsetzung angefordert"
                else -> ""
            }
        if (!pause.isEmpty()) return pause
    }
    val phase = phase(c)
    val questions = if (phase == "finalizing") emptyList() else questions(c)
    if (questions.any { OpenCodeQuestion.isOpen(it) }) return "Braucht Antwort"
    if (
        field(c, "state") == "accepted" &&
            phase == "waiting_input" &&
            (role(c) in interactiveRoles || spec(c)?.optBoolean("manual_turn") == true)
    )
        return "Braucht Antwort"
    for (ticket in list("tickets")) if (field(c, "id") == field(ticket, "execution_command")) {
        val action: IntentState = state(ticket)
        if (snapshotSaveFailed(c)) return status(ticket)
        if (
            action.code.startsWith("execution_") ||
                action == IntentState.DiscussionWaitingRunner ||
                action == IntentState.ImplementationWaitingRunner
        )
            return status(ticket)
    }
    if (runnerOffline(c)) return "Runner offline"
    if (publicationBlocked(c)) return "Übernahme blockiert"
    return when (field(c, "state")) {
        "failed" -> "Fehlgeschlagen"
        "succeeded" -> "Fertig"
        "pending" -> "Wartet auf Start"
        "accepted" ->
            when (phase) {
                "starting" -> "Wird gestartet"
                "finalizing" -> "Wird abgeschlossen"
                "waiting_input" ->
                    when {
                        questions.any { answerQueued(it) } ->
                            "Antwort gespeichert – wartet auf OpenCode"
                        questions.any { !factoryHandoff(it) && field(it, "state") == "unknown" } ->
                            "OpenCode prüft die Antwortzustellung"
                        discussion && questions.none { field(it, "state") == "answered" } ->
                            "In Bearbeitung"
                        else -> "Wird fortgesetzt"
                    }
                "failed",
                "interrupted" -> "Fehlgeschlagen"
                "unknown" -> runnerFeedback(c)
                else -> "In Bearbeitung"
            }

        else -> "Offen"
    }
}

internal fun IntentFlow.implementationAfter(ticket: JSONObject?, revision: Long): JSONObject? {
    if (ticket == null || ticket.optLong("revision", -1) < revision || discussionIntent(ticket))
        return null
    val run = find("commands", field(ticket, "execution_command"))
    return if (
        agent(run) &&
            !discussion(run) &&
            ("pending" != field(run, "state")) &&
            "Implementer" == runRole(run)
    )
        run
    else null
}
