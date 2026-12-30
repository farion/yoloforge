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
import dev.yoloforge.mobile.IntentFlow.DirectActivity
import dev.yoloforge.mobile.IntentFlow.DirectsAttention
import dev.yoloforge.mobile.IntentFlow.Companion.agent
import dev.yoloforge.mobile.IntentFlow.Companion.answerQueued
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.contains
import dev.yoloforge.mobile.IntentFlow.Companion.directOpen
import dev.yoloforge.mobile.IntentFlow.Companion.directPromptReceived
import dev.yoloforge.mobile.IntentFlow.Companion.directStartupLabel
import dev.yoloforge.mobile.IntentFlow.Companion.discussion
import dev.yoloforge.mobile.IntentFlow.Companion.discussionIntent
import dev.yoloforge.mobile.IntentFlow.Companion.factoryHandoff
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.intentColor
import dev.yoloforge.mobile.IntentFlow.Companion.phase
import dev.yoloforge.mobile.IntentFlow.Companion.pillColor
import dev.yoloforge.mobile.IntentFlow.Companion.promptWait
import dev.yoloforge.mobile.IntentFlow.Companion.publicationBlocked
import dev.yoloforge.mobile.IntentFlow.Companion.result
import dev.yoloforge.mobile.IntentFlow.Companion.role
import dev.yoloforge.mobile.IntentFlow.Companion.root
import dev.yoloforge.mobile.IntentFlow.Companion.runRole
import dev.yoloforge.mobile.IntentFlow.Companion.spec
import dev.yoloforge.mobile.IntentFlow.Companion.state

internal fun snapshotSaveFailed(c: JSONObject?): Boolean =
    field(c, "state") == "succeeded" && role(c) in listOf("", "implementer") &&
        spec(c)?.optBoolean("defer_publication") == true && publicationBlocked(c)

internal fun IntentFlow.projectDirectTitle(direct: JSONObject): String {
    if (direct.optBoolean("release_agent")) return "Projekt-Engineer"
    val root: String = field(direct, "root_command_id")
    if (root.isEmpty()) return "Chat"
    val title = field(
        snapshot.optJSONObject("session_titles"),
        "ses_factory_" + root.replace("-", "")
    ).trim { it <= ' ' }
    return if (title.isEmpty() || title == "Factory " + root) "Chat" else title
}

internal fun IntentFlow.directCaption(direct: JSONObject): String {
    val title = directTitle(direct)
    val reference = field(direct, "reference")
    return if (direct.optBoolean("release_agent") || reference.isBlank()) title
        else "$title: $reference"
}

internal fun IntentFlow.projectSessionStatus(c: JSONObject?): String {
    return sessionStatus(c, spec(c) != null && spec(c)!!.optBoolean("discussion"))
}

internal fun IntentFlow.projectConversationStatus(run: JSONObject?, ticket: JSONObject?): String {
    val intent = conversationIntent(run, ticket)
    return if (intent == null) sessionStatus(run) else status(intent)
}

internal fun IntentFlow.projectConversationColor(run: JSONObject?, ticket: JSONObject?): Int {
    val intent = conversationIntent(run, ticket)
    return if (intent == null) pillColor(sessionStatus(run)) else intentColor(intent)
}

internal fun IntentFlow.projectConversationIntent(
    run: JSONObject?,
    ticket: JSONObject?
): JSONObject? {
    // Sessions can be opened from the session list without an explicit Intent.
    var ticket = ticket
    if (ticket == null && discussion(run)) {
        val owner = sessionIntent(root(run))
        if (discussionIntent(owner)) ticket = owner
    }
    if (run != null && discussionIntent(ticket)
        && (root(run) != root(command(ticket)))
    ) return null
    return ticket
}

internal fun IntentFlow.projectDirectPromptQueue(direct: JSONObject?): Boolean {
    return directOpen(direct) && supports(
        if (direct!!.optBoolean("release_agent"))
            "engineer-prompt-queue-v1"
        else
            "direct-prompt-queue-v1"
    )
}

internal fun IntentFlow.projectDirectsAttention(
    project: String?,
    online: Boolean,
    navigation: JSONObject?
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
        if ((project != field(
                direct,
                "project_id"
            )) || !directOpen(direct) || direct.optBoolean("release_agent")
        ) continue
        val status = directActivity(
            direct,
            find("commands", field(direct, "current_command_id")),
            true,
            false,
            false
        )
        needsInput = needsInput or (status.color() == FactoryStyle.PURPLE)
        working = working or status.working
    }
    return if (working)
        (if (needsInput) DirectsAttention.WORKING_NEEDS_INPUT else DirectsAttention.WORKING)
    else
        (if (needsInput) DirectsAttention.NEEDS_INPUT else DirectsAttention.IDLE)
}

internal fun IntentFlow.projectDirectsMenuCount(
    project: String?,
    online: Boolean,
    navigation: JSONObject?
): Int {
    if (project == null || directsAttention(project, online, navigation).icon != 0) return 0
    if (supports("indexed-desktop-reads-v1")) return if (project == field(
            navigation,
            "project_id"
        )
    ) navigation!!.optInt("directs_open", 0) else 0
    var count = 0
    for (direct in list("directs")) if (project == field(direct, "project_id") && directOpen(
            direct
        ) && !direct.optBoolean("release_agent")
    ) count++
    return count
}


private fun IntentFlow.runnerFeedback(run: JSONObject?, direct: JSONObject? = null): String {
    val id = field(run, "runner_id").ifBlank { field(child(direct, "selection"), "runner_id") }
    val label = "Wartet auf Runner-Rückmeldung"
    return if (id.isBlank()) label else "$label: ${runnerName(id) ?: id}"
}

internal fun IntentFlow.projectDirectActivity(
    direct: JSONObject,
    run: JSONObject?,
    online: Boolean,
    sending: Boolean,
    ended: Boolean,
    outcome: String? = null
): DirectActivity {
    if (!online) return DirectActivity("Keine Verbindung zur Factory.", false)
    if ("archived" == field(direct, "state")) return DirectActivity("Archiviert", false)
    if (sending) return DirectActivity("Wird gesendet …", true)
    if (direct.optBoolean("decision_pending")) {
        if (questions(run).any { q -> !factoryHandoff(q) &&
                field(q, "state") in listOf("pending", "rejected") }) return inputActivity(run)
        return DirectActivity("Bereit", false)
    }
    val queueWait: JSONObject? = child(direct, "queue_wait")
    when (field(queueWait, "kind")) {
        "publication" -> return DirectActivity("Wartet auf Git-Übernahme", false)
        "paused" -> return DirectActivity("Projekt pausiert", false)
        "admission" -> return DirectActivity("Antwort wird vorbereitet …", true)
        "current_turn" -> {
            if (mutableListOf<String>(
                    "needs_input",
                    "retry",
                    "finalizing",
                    "recovering"
                ).contains(field(sessionState(run), "kind"))
            ) {
                val current = interactiveActivity(run)
                if (current != null) return current
            }
            return DirectActivity("Antwort wird vorbereitet …", true)
        }

        "retry" -> return DirectActivity(
            "Automatischer Wiederholungsversuch: " + field(
                queueWait,
                "detail"
            ), false, true
        )
    }
    if (field(direct, "current_command_id").isEmpty()) return DirectActivity("Neuer Chat", false)
    val state: String = field(run, "state")
    val project = find("projects", field(direct, "project_id"))
    if ("pending" == state && project != null && project.optBoolean("paused")) return DirectActivity(
        "Projekt pausiert",
        false
    )
    if (run == null) {
        if (direct.optBoolean("preparation_failed")) return DirectActivity(
            "Fehlgeschlagen",
            false
        )
        val runner = find("runners", field(child(direct, "selection"), "runner_id"))
        if ("unreachable" == field(
                runner,
                "connection"
            )
        ) return DirectActivity(runnerFeedback(run, direct), false)
        return DirectActivity("Antwort wird vorbereitet …", true)
    }
    var failure: String = field(child(run, "result"), "workspace_error")
    if (TextPolicy.blank(failure) && "failed" == field(result(run), "phase")) failure =
        field(result(run), "summary")
    if (!TextPolicy.blank(failure)) return DirectActivity(failure, false, true)
    if (direct.optBoolean("preparation_failed")) return DirectActivity("Fehlgeschlagen", false)
    val shared = interactiveActivity(run)
    if (shared != null) return if (shared.working && runnerOffline(run))
        DirectActivity(runnerFeedback(run, direct), false) else shared
    val retrySummary: String = field(child(run, "agent_progress"), "summary")
    if ("accepted" == state && "unknown" == phase(run) && retrySummary.startsWith("Project Engineer:")) return DirectActivity(
        retrySummary,
        false,
        true
    )
    val status = sessionStatus(run)
    if ("Braucht Antwort" == status) return inputActivity(run)
    if ("Fehlgeschlagen" == status) return DirectActivity(status, false)
    if (runnerOffline(run)) return DirectActivity(runnerFeedback(run, direct), false)
    if (!mutableListOf<String>(
            "Wartet auf Start",
            "Fertig",
            "Wird gestartet",
            "In Bearbeitung",
            "Wird fortgesetzt",
            "Wird abgeschlossen"
        ).contains(status)
    ) return DirectActivity(status, false)
    if ("pending" == state) {
        val summary: String = field(child(run, "agent_progress"), "summary")
        if (summary.startsWith("direct-start:runner_wait:")) return DirectActivity(
            summary.substring(
                "direct-start:runner_wait:".length
            ), false
        )
        return DirectActivity("Antwort wird vorbereitet …", true)
    }
    if ("prepare_workspace" == field(
            run,
            "kind"
        ) && "succeeded" == state
    ) return DirectActivity("Antwort wird vorbereitet …", true)
    if ("accepted" == state && "waiting_input" == phase(run)) return inputActivity(run)
    if ("succeeded" == state || "succeeded" == phase(run)) return DirectActivity(
        "Fertig",
        false
    )
    val promptWait: DirectActivity? = if ("accepted" == state) promptWait(run) else null
    if (promptWait != null) return promptWait
    val step: String? = if ("accepted" == state && "starting" == phase(run)) directStartupLabel(
        field(
            child(
                run,
                "agent_progress"
            ), "summary"
        )
    ) else null
    return DirectActivity(
        if (step != null) step else if (directPromptReceived(run)) "Antwort entsteht …" else "Antwort wird vorbereitet …",
        true
    )
}

private fun IntentFlow.inputActivity(run: JSONObject?): DirectActivity {
    val approval = questions(run).any { q ->
        !factoryHandoff(q) && field(q, "state") in listOf("pending", "rejected") &&
            field(child(q, "external"), "kind") == "permission"
    }
    return DirectActivity(if (approval) "Freigabe erforderlich" else "Deine Antwort erforderlich", false)
}

internal fun IntentFlow.projectSessionState(run: JSONObject?): JSONObject? {
    return if (run == null) null else child(child(snapshot, "session_states"), field(run, "id"))
}

internal fun IntentFlow.projectInteractiveActivity(run: JSONObject?): DirectActivity? {
    val state = sessionState(run)
    if ("preparing" == field(state, "kind") && "starting" == phase(run)) {
        val label: String? = directStartupLabel(field(child(run, "agent_progress"), "summary"))
        if (label != null) return DirectActivity(label, true)
    }
    return when (field(state, "kind")) {
        "preparing", "delivering", "waiting_turn" -> DirectActivity("Antwort wird vorbereitet …", true)
        "working", "finalizing" -> DirectActivity("Antwort entsteht …", true)
        "needs_input" -> inputActivity(run)
        "recovering" -> DirectActivity("Session wird wiederhergestellt", true)
        "paused" -> DirectActivity("Projekt pausiert", false)
        "retry" -> DirectActivity(
            "Automatischer Wiederholungsversuch: " + field(
                state,
                "detail"
            ), false, true
        )

        "failed" -> DirectActivity("Fehlgeschlagen", false, true)
        "idle" -> DirectActivity("Fertig", false)
        else -> null
    }
}

internal fun IntentFlow.projectImplementationStartupLabel(ticket: JSONObject?): String? {
    val status: IntentState = state(ticket)
    if (!java.util.List.of<IntentState>(
            IntentState.ImplementationPreparing,
            IntentState.ImplementationStarting,
            IntentState.InProgress
        ).contains(status)
    ) return null
    val run = find("commands", field(ticket, "execution_command"))
    val workspace = "prepare_workspace" == field(
        run,
        "kind"
    ) && status == IntentState.ImplementationPreparing
    if (!workspace && (!agent(run) || discussion(run) || !mutableListOf<String>(
            "",
            "implementer"
        ).contains(role(run)))
    ) return null
    val base = sessionStatus(run)
    if ("pending" == field(
            run,
            "state"
        ) && "Wartet auf Start" == base
    ) return "Warte auf Runner"
    if (("accepted" != field(
            run,
            "state"
        )) || ("starting" != phase(run)) || ("Wird gestartet" != base)
    ) return null
    return directStartupLabel(field(child(run, "agent_progress"), "summary"))
}

internal fun IntentFlow.projectSessionStatus(c: JSONObject?, discussion: Boolean): String {
    for (closed in list("session_closures")) if (root(c) == field(
            closed,
            "root_command_id"
        )
    ) return "Session geschlossen"
    for (stopped in list("runtime_terminations")) if (field(c, "id") == field(
            stopped,
            "command_id"
        )
    ) return when (field(stopped, "state")) {
        "stopped" -> "Runtime beendet"
        "requested" -> "Beendigung angefordert"
        else -> "Wartet auf Runner-Stopp"
    }
    for (control in list("controls")) if (field(c, "stream_id") == field(
            control,
            "stream_id"
        )
    ) {
        val pause = when (field(control, "state")) {
            "held_before_execution", "frozen" -> "Pausiert"
            "session_interrupted" -> "OpenCode-Turn pausiert"
            "requested" -> "Pause angefordert – wartet auf Runner"
            "interrupt_unverified" -> "Wartet auf Runner-Stopp"
            "resume_requested" -> "Fortsetzung angefordert"
            else -> ""
        }
        if (!pause.isEmpty()) return pause
    }
    if (needsAnswer(c)) return "Braucht Antwort"
    for (ticket in list("tickets")) if (field(c, "id") == field(ticket, "execution_command")) {
        val action: IntentState = state(ticket)
        if (snapshotSaveFailed(c)) return status(ticket)
        if (action.code.startsWith("execution_") || action == IntentState.DiscussionWaitingRunner || action == IntentState.ImplementationWaitingRunner) return status(
            ticket
        )
    }
    if (runnerOffline(c)) return "Runner offline"
    if (publicationBlocked(c)) return "Übernahme blockiert"
    return when (field(c, "state")) {
        "failed" -> "Fehlgeschlagen"
        "succeeded" -> "Fertig"
        "pending" -> "Wartet auf Start"
        "accepted" -> when (phase(c)) {
            "starting" -> "Wird gestartet"
            "finalizing" -> "Wird abgeschlossen"
            "waiting_input" -> if (questions(c).stream()
                    .anyMatch { q -> Companion.answerQueued(q) }
            ) "Antwort gespeichert – wartet auf OpenCode" else if (questions(c).stream()
                    .anyMatch { q: JSONObject? ->
                        !factoryHandoff(q) && "unknown" == field(
                            q,
                            "state"
                        )
                    }
            ) "OpenCode prüft die Antwortzustellung" else if (discussion && questions(c).stream()
                    .noneMatch { q: JSONObject? -> "answered" == field(q, "state") }
            ) "In Bearbeitung" else "Wird fortgesetzt"

            "failed", "interrupted" -> "Fehlgeschlagen"
            "unknown" -> runnerFeedback(c)
            else -> "In Bearbeitung"
        }

        else -> "Offen"
    }
}

internal fun IntentFlow.projectImplementationAfter(
    ticket: JSONObject?,
    revision: Long
): JSONObject? {
    if (ticket == null || ticket.optLong(
            "revision",
            -1
        ) < revision || discussionIntent(ticket)
    ) return null
    val run = find("commands", field(ticket, "execution_command"))
    return if (agent(run) && !discussion(run) && ("pending" != field(
            run,
            "state"
        )) && "Implementer" == runRole(run)
    ) run else null
}
