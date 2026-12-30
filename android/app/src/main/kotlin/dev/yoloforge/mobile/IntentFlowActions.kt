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
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentFlow.Companion.agent
import dev.yoloforge.mobile.IntentFlow.Companion.answerQueued
import dev.yoloforge.mobile.IntentFlow.Companion.blocksImplementationPrompt
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.contains
import dev.yoloforge.mobile.IntentFlow.Companion.discussion
import dev.yoloforge.mobile.IntentFlow.Companion.discussionIntent
import dev.yoloforge.mobile.IntentFlow.Companion.factoryHandoff
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.hasReviewSnapshot
import dev.yoloforge.mobile.IntentFlow.Companion.lifecycle
import dev.yoloforge.mobile.IntentFlow.Companion.live
import dev.yoloforge.mobile.IntentFlow.Companion.permits
import dev.yoloforge.mobile.IntentFlow.Companion.phase
import dev.yoloforge.mobile.IntentFlow.Companion.publicationBlocked
import dev.yoloforge.mobile.IntentFlow.Companion.readOnly
import dev.yoloforge.mobile.IntentFlow.Companion.result
import dev.yoloforge.mobile.IntentFlow.Companion.role
import dev.yoloforge.mobile.IntentFlow.Companion.root
import dev.yoloforge.mobile.IntentFlow.Companion.runRole
import dev.yoloforge.mobile.IntentFlow.Companion.spec
import dev.yoloforge.mobile.IntentFlow.Companion.state
import dev.yoloforge.mobile.IntentFlow.Companion.unknownActiveAnswer

internal fun IntentFlow.projectDeleteBlocker(
    ticket: JSONObject?,
    online: Boolean,
    pending: String?
): String? {
    if (ticket == null) return "Kein Intent ausgewählt."
    if (!online) return "Keine Verbindung zur Factory."
    if (!supports("delete-intent-v2")) return "Die Factory-Version unterstützt diese Aktion noch nicht."
    return pending
}

internal fun IntentFlow.projectManual(root: String): Boolean {
    return contains(snapshot.optJSONArray("manual_sessions"), root)
}

internal fun IntentFlow.projectDeferredManualTurn(root: String): JSONObject? {
    for (command in list("deferred_manual_turns")) if (root == root(command)) return command
    return null
}

internal fun IntentFlow.projectEditable(ticket: JSONObject?): Boolean {
    return permits(
        ticket,
        "edit"
    ) && (state(ticket) == IntentState.Draft || contains(
        snapshot.optJSONArray("editable_tasks"),
        field(ticket, "id")
    ))
}

internal fun IntentFlow.projectActionBlocker(ticket: JSONObject?, action: IntentAction): String? {
    if (!supports(IntentState.CAPABILITY)) return IncompatibleServer().message
    if (!action.permittedBy(state(ticket))) return "Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."
    if (action == IntentAction.Accept) return null
    if (action == IntentAction.Archive || action == IntentAction.Unarchive) {
        return if (!supports(UNARCHIVE_CAPABILITY)) "Factory aktualisieren." else null
    }
    if (state(ticket) == IntentState.Draft) return "Gib den Entwurf zuerst frei."
    val execution = find("commands", field(ticket, "execution_command"))
    if (execution != null) {
        val deferred = deferredManualTurn(root(execution))
        if (deferred != null && "pending" == field(
                deferred,
                "state"
            )
        ) return "Ein Chat-Prompt wartet bereits auf den laufenden Turn."
    }
    val requested = find("commands", field(ticket, "requested_session"))
    for (run in list("commands")) if (live(run) && (execution != null && field(
            execution,
            "stream_id"
        ) == field(run, "stream_id") || requested != null && field(
            requested,
            "stream_id"
        ) == field(run, "stream_id") || run === routing(ticket) || sameStream(
            run,
            ticket
        ) || field(ticket, "id") == field(spec(run), "review_of"))
    ) return "Für den Intent läuft noch ein Auftrag oder er ist bereits eingeplant."
    if (execution == null && !field(
            ticket,
            "execution_command"
        ).isEmpty() && "in_progress" == lifecycle(ticket)
    ) return "Für den Intent läuft noch ein Auftrag oder er ist bereits eingeplant."
    val project = find("projects", field(ticket, "project_id"))
    if (action != IntentAction.Requeue && project != null && project.optBoolean("paused")) return "Setze zuerst das pausierte Projekt fort."
    if (action == IntentAction.Validate || action == IntentAction.Merge) {
        val source = publicationSource(execution)
        if (source == null || ("succeeded" != field(source, "state")) || readOnly(source)
            || child(
                child(source, "workspace_spec"),
                "target_git"
            ) != null || ("succeeded" != field(
                result(source),
                "phase"
            )) || field(result(source), "summary").trim { it <= ' ' }.isEmpty()
        ) return "Kein abgeschlossener Arbeitsstand vorhanden. Starte zuerst die Implementierung."
        if (source !== execution && field(
                result(execution),
                "summary"
            ).startsWith("[yoloforge:publication-confirmed]")
        ) return "Arbeitsstand bereits übernommen. Reihe den Intent neu ein."
        var after = false
        for (run in list("commands")) {
            if (after && run !== execution && field(source, "stream_id") == field(
                    run,
                    "stream_id"
                )
                && agent(run) && ("merger" != role(run))
            ) return "Ein neuerer Lauf hat den Arbeitsstand abgelöst. Starte die Implementierung erneut."
            if (field(source, "id") == field(run, "id")) after = true
        }
        if (questions(source).stream()
                .anyMatch { q: JSONObject? -> MainActivity.questionOpen(q) || answerQueued(q) }
        ) return "Kläre zuerst die offenen Fragen oder reihe den Intent neu ein."
        if (action == IntentAction.Merge && (!hasReviewSnapshot(source) || field(
                result(source),
                "summary"
            ).contains("\n[yoloforge:no-git-changes]")
                    || child(child(source, "workspace_spec"), "setup") == null)
        ) return "Kein unveröffentlichter Git-Snapshot mit Änderungen vorhanden."
    }
    return null
}

internal fun IntentFlow.projectNativePromptQueue(command: JSONObject?): Boolean {
    val capability = "session-prompt-queue-v1"
    val runner = find("runners", field(command, "runner_id"))
    val spec: JSONObject? = spec(command)
    return agent(command) && live(command)
            && mutableListOf<String>(
        "",
        "starting",
        "running",
        "waiting_input"
    ).contains(phase(command))
            && spec != null && (spec.optBoolean("factory_handoff") || spec.optBoolean("manual_turn") || spec.optBoolean(
        "discussion"
    ) || manual(root(command))
            || mutableListOf<String>("direct", "release-agent").contains(role(command)))
            && supports(capability) && runner != null && contains(
        runner.optJSONArray("capabilities"),
        capability
    )
            && (if (discussion(command)) discussionQuestionBlocker(command) == null else !promptBlocked(
        root(command)
    ))
}

internal fun IntentFlow.projectPromptBlocked(root: String): Boolean {
    return promptQuestionBlocker(latestRun(root)) != null
}

internal fun IntentFlow.projectDiscussionQuestionBlocker(run: JSONObject?): String? {
    return promptQuestionBlocker(run)
}

internal fun IntentFlow.projectPromptQuestionBlocker(run: JSONObject?): String? {
    // The Factory checks questions on the assigned turn, not the whole transcript.
    // An unknown delivery only blocks another prompt while that turn is still accepted.
    val questions = questions(run)
    questions.removeIf { q -> Companion.factoryHandoff(q) }
    if (questions.stream()
            .anyMatch { q -> MainActivity.questionOpen(q) }
    ) return "Beantworte zuerst die offene Frage in dieser Session."
    if (questions.stream()
            .anyMatch { q -> Companion.answerQueued(q) }
    ) return "Warte, bis OpenCode die gespeicherte Antwort verarbeitet hat."
    if (questions.stream()
            .anyMatch { q: JSONObject? -> "pending" == field(q, "state") }
    ) return "Warte, bis die Factory die offene Frage verarbeitet hat."
    if (questions.stream()
            .anyMatch { q: JSONObject? -> unknownActiveAnswer(run, q) }
    ) return "OpenCode hat den Empfang der gespeicherten Antwort nicht bestätigt."
    return null
}

internal fun IntentFlow.projectCanAssign(command: JSONObject?): Boolean {
    if (!agent(command) || readOnly(command) || mutableListOf<String>(
            "merger",
            "direct",
            "release-agent",
            "approved-publication"
        ).contains(role(command))
    ) return false
    val root: String = root(command)
    val stream: String = field(command, "stream_id")
    if (list("session_closures").stream()
            .anyMatch { c: JSONObject? -> root == field(c, "root_command_id") }
        || list("draft_resets").stream()
            .anyMatch { c: JSONObject? -> root == field(c, "root_id") }
    ) return false
    for (c in list("runtime_terminations")) if (root == root(
            find(
                "commands",
                field(c, "command_id")
            )
        )
    ) return false
    return list("commands").stream().noneMatch { c: JSONObject? ->
        stream == field(c, "stream_id") && "merger" == role(c)
                && (!field(spec(c), "prompt").startsWith("factory_direct_merge=")
                || field(result(c), "summary").startsWith("[yoloforge:publication-confirmed]"))
    }
}

internal fun IntentFlow.projectCanTakeOver(ticket: JSONObject?, command: JSONObject?): Boolean {
    if (ticket == null || !canAssign(command) || ("Implementer" != runRole(command)) || (field(
            command,
            "id"
        ) != field(ticket, "execution_command")) || !permits(
            ticket,
            "manual"
        ) || discussionIntent(ticket) || blocksImplementationPrompt(ticket)
    ) return false
    val commands = list("commands")
    for (i in commands.indices.reversed()) {
        val candidate: JSONObject? = commands.get(i)
        if (field(command, "stream_id") != field(candidate, "stream_id")) continue
        if (field(command, "id") != field(candidate, "id")) return false
        break
    }
    val setup: JSONObject? = child(child(command, "workspace_spec"), "setup")
    val source: String = field(setup, "repository_source")
    return spec(command) != null && (spec(command)!!.optBoolean("defer_publication") || setup != null && field(
        setup,
        "repository_path"
    ).isEmpty() && (source == "factory:managed" || source.startsWith("/")
            || source.startsWith("\\\\") || source.matches("^[A-Za-z]:[/\\\\].*".toRegex())))
}

internal fun IntentFlow.projectCanReturnToDraft(
    ticket: JSONObject?,
    problem: JSONObject?,
    command: JSONObject?
): Boolean {
    val capability = "intent-draft-reset-v1"
    val mergerCapability = "intent-merger-draft-reset-v1"
    if (!permits(ticket, "retry") || !supports(capability) || !agent(command) || (field(
            problem,
            "command_id"
        ) != field(command, "id")) || !role(command).isEmpty() || readOnly(command) || child(
            child(command, "workspace_spec"),
            "target_git"
        ) != null
    ) return false
    val phase: String = field(result(command), "phase")
    if ("failed" != phase && !("succeeded" == phase && publicationBlocked(command))) return false
    val runner = runner(command)
    if (runner == null || !contains(
            runner.optJSONArray("capabilities"),
            capability
        )
    ) return false
    var laterMerger = false
    var after = false
    for (c in list("commands")) {
        if (after && field(command, "stream_id") == field(
                c,
                "stream_id"
            ) && "merger" == role(c)
        ) laterMerger = true
        if (field(command, "id") == field(c, "id")) after = true
    }
    return !laterMerger || supports(mergerCapability) && contains(
        runner.optJSONArray("capabilities"),
        mergerCapability
    )
}

internal fun IntentFlow.projectProblemOpen(problem: JSONObject?): Boolean {
    if (problem == null) return false
    val ticket = find("tickets", field(problem, "ticket_id"))
    if (ticket == null || find("projects", field(ticket, "project_id")) == null) return false
    val intent: IntentState = state(ticket)
    if (intent == IntentState.Draft || !intent.requiresAttention() && intent != IntentState.RecoveryQueued) return false
    val status = intent.lifecycle
    val command: String = field(problem, "command_id")
    for (reset in list("draft_resets")) if (field(problem, "ticket_id") == field(
            reset,
            "ticket_id"
        ) && command == field(reset, "command_id")
    ) return false
    return command == field(
        ticket,
        "execution_command"
    ) && ("recovery_queued" == status || "in_progress" == status)
            || "reassign_session" == field(
        problem,
        "solution"
    ) && ("backlog" == status || "ready" == status)
            && ticket.isNull("execution_command") && command == field(
        ticket,
        "requested_session"
    )
}

internal fun IntentFlow.projectQuestions(command: JSONObject?): MutableList<JSONObject> {
    val result: MutableList<JSONObject> = ArrayList<JSONObject>()
    if (command != null) for (q in list("questions")) if (field(command, "id") == field(
            q,
            "command_id"
        )
    ) result.add(q)
    return result
}

internal fun IntentFlow.projectNeedsAnswer(command: JSONObject?): Boolean {
    return "finalizing" != phase(command) && (questions(command).stream()
        .anyMatch { q -> MainActivity.questionOpen(q) }
            || "accepted" == field(command, "state") && "waiting_input" == phase(command)
            && (mutableListOf<String>("direct", "release-agent").contains(role(command))
            || spec(command) != null && spec(command)!!.optBoolean("manual_turn")))
}
