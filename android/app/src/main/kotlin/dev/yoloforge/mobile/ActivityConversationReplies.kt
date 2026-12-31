package dev.yoloforge.mobile

import android.util.Log
import android.view.View
import dev.yoloforge.mobile.ConversationHistory.sources
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentFlow.PhaseStatus
import dev.yoloforge.mobile.IntentFlow.PhaseTab
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.MainActivity.Companion.MANUAL_PROMPT
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeQuestion.Reply
import dev.yoloforge.mobile.PromptDelivery.target
import dev.yoloforge.mobile.PromptDeliveryNotices.changed
import dev.yoloforge.mobile.SentDraft.matches
import java.util.stream.Collectors
import kotlin.math.min
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal fun ActivityConversation.updatePhaseTabs(flow: IntentFlow, owner: JSONObject?) {
    with(this@updatePhaseTabs.owner) {
        with(this@updatePhaseTabs) {
            val showTabs = owner != null
            val showLogs = showTabs && !owner.optBoolean("draft")
            val showIntegration = showLogs && (integrator || flow.hasIntegration(owner))
            val allPhases = if (showTabs) flow.phaseTabs(owner) else emptyList()
            val phases = allPhases.filterNot { it.phase == RunPhase.ORCHESTRATOR }
            fun status(phase: PhaseTab): PhaseStatus {
                val shown = phase.shown(if (phase.phase == RunPhase.MERGER) null else run)
                return flow.phaseStatus(owner, phase, shown?.run, online, ::phaseTurnEnded)
            }
            val statuses = phases.map(::status)
            val orchestratorStatus =
                allPhases.firstOrNull { it.phase == RunPhase.ORCHESTRATOR }?.let(::status)
                    ?: PhaseStatus.IDLE
            val integrationStatus =
                allPhases.firstOrNull { it.phase == RunPhase.MERGER }?.let(::status)
                    ?: flow.phaseStatus(
                        owner,
                        PhaseTab(RunPhase.MERGER, emptyList()),
                        null,
                        online,
                    ) {
                        false
                    }
            val orchestratorSelected = showingOrchestrator()
            val intentSelected = intentPane == IntentPane.INTENT
            val key =
                flow.presentationRunnerId(owner, run) +
                    "/" +
                    IntentFlow.field(owner, "id") +
                    "/" +
                    showLogs +
                    "/" +
                    showIntegration +
                    "/" +
                    integrator +
                    "/" +
                    orchestratorSelected +
                    "/" +
                    intentSelected +
                    "/" +
                    IntentFlow.field(run, "id") +
                    "/" +
                    phases
                        .stream()
                        .map<String> { phase ->
                            phase!!.phase.toString() +
                                ":" +
                                phase.attempts
                                    .stream()
                                    .map<String> { choice -> choice!!.run.optString("id") }
                                    .collect(Collectors.joining(","))
                        }
                        .collect(Collectors.joining("/")) +
                    statuses +
                    orchestratorStatus +
                    integrationStatus +
                    "/" +
                    IntentFlow.field(owner, "status") +
                    "/" +
                    IntentFlow.field(owner, "state_changed_unix_ms")
            if (key == phaseKey) return
            phaseKey = key
            phaseStrip!!.setVisibility(if (showTabs) View.VISIBLE else View.GONE)
            val entries = ArrayList<PhaseSelectorView.Entry>()
            if (showTabs)
                entries.add(
                    PhaseSelectorView.Entry(
                        "Intent",
                        R.drawable.ic_lightbulb,
                        FactoryStyle.BLUE,
                        intentSelected,
                        {
                            if (!intentSelected)
                                session(null, owner, back, -1, false, IntentPane.INTENT)
                        },
                        emptyList(),
                    )
                )
            if (showTabs)
                entries.add(
                    PhaseSelectorView.Entry(
                        "Orchestrator",
                        orchestratorStatus.icon,
                        orchestratorStatus.color,
                        orchestratorSelected,
                        if (showLogs)
                            fun() {
                                if (!orchestratorSelected) openOrchestrator(owner, back)
                            }
                        else null,
                        emptyList(),
                    )
                )
            var i = 0
            while (showTabs && i < phases.size) {
                val phase = phases.get(i)
                if (phase.phase == RunPhase.MERGER) {
                    i++
                    continue
                }
                val shown = phase.shown(run)
                val selected =
                    shown != null &&
                        !integrator &&
                        !orchestratorSelected &&
                        !intentSelected &&
                        shown.matches(run)
                val phaseLabel = phase.phase.label
                val attempts = ArrayList<PhaseSelectorView.Entry>()
                if (phase.attempts.size > 1) {
                    for (attempt in phase.attempts) {
                        val `when` = date(attempt.run.optLong("created_unix_ms"))
                        val label = attempt.label + (if (`when`.isEmpty()) "" else " · " + `when`)
                        attempts.add(
                            PhaseSelectorView.Entry(
                                label,
                                statuses[i].icon,
                                statuses[i].color,
                                attempt.matches(run),
                                { session(attempt.run, owner, back) },
                                emptyList(),
                            )
                        )
                    }
                }
                entries.add(
                    PhaseSelectorView.Entry(
                        phaseLabel,
                        statuses[i].icon,
                        statuses[i].color,
                        selected,
                        if (showLogs && shown != null)
                            fun() {
                                if (!selected) session(shown.run, owner, back)
                            }
                        else null,
                        attempts,
                    )
                )
                i++
            }
            if (showTabs)
                entries.add(
                    PhaseSelectorView.Entry(
                        "Integrator",
                        integrationStatus.icon,
                        integrationStatus.color,
                        integrator,
                        if (showIntegration)
                            fun() {
                                if (!integrator) openIntentIntegration(owner, back)
                            }
                        else null,
                        emptyList(),
                    )
                )
            val runner = infrastructureObservations.connections.intent(flow, owner, run)
            fun timed(entry: PhaseSelectorView.Entry): PhaseSelectorView.Entry =
                entry.copy(
                    intentState =
                        if (entry.icon == R.drawable.ic_clock && owner != null)
                            IntentFlow.state(owner)
                        else null,
                    stateSince = owner?.optLong("state_changed_unix_ms") ?: 0L,
                    runner = runner,
                    attempts = entry.attempts.map { timed(it) },
                )
            phaseStrip!!.render(entries.map { timed(it) })
        }
    }
}

internal fun ActivityConversation.resolvedQuestions(flow: IntentFlow): MutableList<JSONObject> {
    with(this@resolvedQuestions.owner) {
        with(this@resolvedQuestions) {
            val rows: MutableMap<String, JSONObject> = LinkedHashMap<String, JSONObject>()
            for (q in displayedQuestions!!) rows.put(q.optString("id"), q)
            for (header in flow.list("questions")) {
                var header = header
                val id = header.optString("id")
                val row = rows.get(id)
                if (row != null && row.optLong("revision") > header.optLong("revision")) continue
                if (!ConversationQuestions.metadata(header)) {
                    // Live updates need not repeat the original receipt time.
                    if (
                        row != null &&
                            !row.isNull("observed_unix_ms") &&
                            header.isNull("observed_unix_ms")
                    ) {
                        try {
                            header =
                                JSONObject(header.toString())
                                    .put("observed_unix_ms", row.getLong("observed_unix_ms"))
                        } catch (e: JSONException) {
                            throw IllegalStateException(e)
                        }
                    }
                    rows.put(id, header)
                } else if (row != null && row.optLong("revision") < header.optLong("revision"))
                    rows.remove(id)
            }
            return ArrayList<JSONObject>(rows.values)
        }
    }
}

internal fun ActivityConversation.answerPath(question: OpenCodeQuestion): String {
    with(this@answerPath.owner) {
        with(this@answerPath) {
            return "/v1/questions/" + question.id() + "/answer"
        }
    }
}

internal fun ActivityConversation.updateQuestionTool(
    flow: IntentFlow,
    open: MutableList<JSONObject>,
) {
    with(this@updateQuestionTool.owner) {
        with(this@updateQuestionTool) {
            val sources: MutableSet<String> =
                HashSet<String>(sources(flow, run, ticket, integrator))
            sources.add(IntentFlow.field(run, "id"))
            toolQuestions =
                resolvedQuestions(flow)
                    .filter { q -> sources.contains(q.optString("command_id")) }
                    .filter { q ->
                        navigation.mainSession.isBlank() || navigation.acceptsQuestion(q)
                    }
                    .mapNotNull { row -> OpenCodeQuestion.from(row) }
                    .toMutableList()
            var pending: JSONObject? = null
            try {
                pending = vault.get("pending")
                if (pending != null && api().base != pending.optString("base")) pending = null
            } catch (e: Exception) {
                Log.w("YoloForge", "Could not read pending answer", e)
            }
            for (q in toolQuestions) {
                submittedAnswers.keys.removeIf { version ->
                    version.startsWith(q.id() + ":") &&
                        (version != q.version() || !OpenCodeQuestion.isOpen(q.row))
                }
                if (
                    OpenCodeQuestion.isOpen(q.row) &&
                        pending != null &&
                        answerPath(q) == pending.optString("path")
                ) {
                    val body = pending.optJSONObject("body")
                    if (
                        body != null &&
                            body.optLong("expected_revision") == q.row.optLong("revision")
                    )
                        body.optJSONObject("answer")?.let { answer ->
                            submittedAnswers[q.version()] = answer
                        }
                }
            }
            val available =
                open
                    .mapNotNull { row -> OpenCodeQuestion.from(row) }
                    .filter { q ->
                        !IntentFlow.factoryHandoff(q.row) &&
                            (OpenCodeQuestion.isOpen(q.row) ||
                                IntentFlow.answerQueued(q.row) ||
                                "unknown" == q.row.optString("state") &&
                                    q.row.optJSONObject("answer") != null)
                    }
                    .sortedWith(
                        compareBy<OpenCodeQuestion> {
                                !OpenCodeQuestion.isOpen(it.row) ||
                                    submittedAnswers.containsKey(it.version())
                            }
                            .thenBy { it.id() }
                    )
            val next = if (available.isEmpty()) null else available.get(0)
            val changed =
                if (reply == null) next != null
                else next == null || next.version() != reply!!.question.version()
            if (changed) {
                val previous = reply
                saveReplyDraft()
                reply = null
                directPromptInsteadOfAnswer = false
                if (next != null) {
                    var draft: JSONObject? = null
                    try {
                        if (OpenCodeQuestion.isOpen(next.row))
                            draft = vault.get(replyDraftKey(next))
                    } catch (e: Exception) {
                        Log.w("YoloForge", "Could not read question draft", e)
                    }
                    reply = Reply(next, draft)
                    val restoredIndex =
                        conversationModel.restoredReplyIndex(next.version(), reply!!.choices.size)
                    if (restoredIndex != null) reply!!.index = restoredIndex
                    else {
                        if (previous != null && previous.question.id() == next.id())
                            reply!!.index = min(previous.index, reply!!.choices.size)
                        if (reply!!.multi() && !OpenCodeQuestion.isOpen(next.row))
                            reply!!.index = reply!!.choices.size
                    }
                } else if (
                    previous != null &&
                        toolQuestions.stream().anyMatch { q ->
                            q.id() == previous.question.id() &&
                                "answered" == q.row.optString("state")
                        }
                ) {
                    try {
                        vault.put(replyDraftKey(previous.question), null)
                    } catch (e: Exception) {
                        Log.w("YoloForge", "Could not clear question draft", e)
                    }
                }
            }
            renderReplyControls()
            updateReplyComposer()
            renderMessages()
        }
    }
}

internal fun ActivityConversation.replyDraftKey(question: OpenCodeQuestion): String {
    with(this@replyDraftKey.owner) {
        with(this@replyDraftKey) {
            return "opencode-reply:" + api().base + ":" + question.id()
        }
    }
}

internal fun ActivityConversation.saveReplyDraft() {
    with(this@saveReplyDraft.owner) {
        with(this@saveReplyDraft) {
            if (reply == null || !OpenCodeQuestion.isOpen(reply!!.question.row)) return
            if (editor != null) editor!!.flushEdit()
            try {
                vault.put(replyDraftKey(reply!!.question), reply!!.draft())
            } catch (e: Exception) {
                Log.w("YoloForge", "Could not save question draft", e)
            }
        }
    }
}

internal fun ActivityConversation.replyLocked(): Boolean {
    with(this@replyLocked.owner) {
        with(this@replyLocked) {
            return reply != null &&
                (!OpenCodeQuestion.isOpen(reply!!.question.row) ||
                    submittedAnswers.containsKey(reply!!.question.version()))
        }
    }
}

internal fun ActivityConversation.selectReplyTab(index: Int) {
    with(this@selectReplyTab.owner) {
        with(this@selectReplyTab) {
            if (reply == null || reply!!.index == index) return
            saveReplyDraft()
            reply!!.index = index
            renderReplyControls()
            updateReplyComposer()
        }
    }
}

internal fun ActivityConversation.updateReplyTabs() {
    with(this@updateReplyTabs.owner) { with(this@updateReplyTabs) { renderReplyControls() } }
}

internal fun ActivityConversation.renderReplyControls() {
    with(this@renderReplyControls.owner) {
        with(this@renderReplyControls) {
            val directQueue = navigation.selected == null && intentFlow().directPromptQueue(direct)
            conversationModel.presentReply(
                reply,
                replyLocked(),
                directQueue,
                directPromptInsteadOfAnswer,
            )
        }
    }
}

internal fun ActivityConversation.questionBlocked(): String? {
    with(this@questionBlocked.owner) {
        with(this@questionBlocked) {
            if (intentStateIncompatible) return IncompatibleServer().message
            if (!online) return "Keine Verbindung zur Factory."
            val delivery = sessionWriteBlocker()
            if (delivery != null) return delivery
            if (
                navigation.selected == null &&
                    ticket != null &&
                    !IntentFlow.permits(ticket, "answer")
            )
                return "Der Intent-Zustand erlaubt derzeit keine Antwort."
            return null
        }
    }
}

internal fun ActivityConversation.updateReplyComposer() {
    with(this@updateReplyComposer.owner) {
        with(this@updateReplyComposer) {
            if (reply != null && editor != null) editor!!.flushEdit()
            if (
                reply == null ||
                    directPromptInsteadOfAnswer && intentFlow().directPromptQueue(direct)
            ) {
                if (editor != null) {
                    editor!!.leaveAnswerMode()
                    showNormalPrompt()
                }
                return
            }
            if (editor == null) {
                val root = IntentFlow.root(run)
                val path =
                    if (directId == null) "/v1/commands/" + root + MANUAL_PROMPT
                    else "/v1/directs/" + directId + "/prompt"
                editor = sessionComposer(path, path, null, normalEditorBlocker)
                if (editor == null) return
            }
            val choice = reply!!.active()
            val locked = replyLocked()
            editor!!.answerMode(
                if (choice == null) "" else choice.editorText(),
                choice != null && choice.editable() && !locked,
                answerMode@{
                    if (replyLocked()) return@answerMode
                    if (reply!!.multi() && !reply!!.review()) selectReplyTab(reply!!.choices.size)
                    else submitReply()
                },
                if (choice == null) null
                else
                    { text ->
                        choice.text = text
                        updateReplyTabs()
                        updateReplyAction()
                    },
            )
            updateReplyAction()
        }
    }
}

internal fun ActivityConversation.updateReplyAction() {
    with(this@updateReplyAction.owner) {
        with(this@updateReplyAction) {
            val navigation = reply!!.multi() && !reply!!.review()
            val label =
                if (navigation) "Prüfen & absenden"
                else if (reply!!.multi()) "Antworten absenden" else "Antwort abgeben"
            var blocked =
                if (replyLocked()) "Antwort wartet auf OpenCode."
                else if (navigation) null else questionBlocked()
            if (!navigation && blocked == null && !reply!!.ready())
                blocked = "Ergänze die fehlenden oder ungültigen Antworten."
            editor!!.action(label, blocked, true)
            val current = reply
            val target = editor
            val locked = replyLocked()
            target!!.answerImages(current!!.images, locked, { this.saveReplyDraft() })
            target.pasteAnswerImage = null
            if (questionImagesSupported(current.question.row)) {
                val choice = current.active()
                if (!locked && questionBlocked() == null && choice != null && choice.editable()) {
                    target.pasteAnswerImage = paste@{ uri ->
                        if (
                            liveConversation != this ||
                                reply != current ||
                                editor != target ||
                                replyLocked() ||
                                questionBlocked() != null
                        )
                            return@paste
                        try {
                            appendImage(uri, current.images)
                            saveReplyDraft()
                            updateReplyAction()
                        } catch (failure: Exception) {
                            toast(failure.message)
                        }
                    }
                }
                target.answerAttachmentAction(
                    if (locked) "Antwort wartet auf OpenCode." else questionBlocked(),
                    {
                        pickQuestionImage { uri ->
                            if (
                                liveConversation != this ||
                                    reply != current ||
                                    editor != target ||
                                    replyLocked()
                            )
                                return@pickQuestionImage
                            try {
                                appendImage(uri, current.images)
                                saveReplyDraft()
                                updateReplyAction()
                            } catch (failure: Exception) {
                                toast(failure.message)
                            }
                        }
                    },
                )
            }
        }
    }
}

internal fun ActivityConversation.submitReply() {
    with(this@submitReply.owner) {
        with(this@submitReply) {
            val current = reply
            if (
                current == null ||
                    replyLocked() ||
                    questionBlocked() != null ||
                    !current.ready() ||
                    current.multi() && !current.review()
            )
                return
            try {
                if (vault.get("pending") != null) {
                    deliveryNotice()
                    return
                }
                val answer = current.answer()
                if (!compatibleIntentSnapshot(true)) return
                val body = answerRequest(current.question.row, answer)
                if (!current.images.isEmpty()) body.put("images", JSONArray(current.images))
                saveReplyDraft()
                Outbox(vault).prepare(api(), "POST", answerPath(current.question), body)
                submittedAnswers.put(current.question.version(), answer)
                retry(null)
                update(intentFlow(), run, ticket, direct)
                scrollToEnd()
            } catch (e: Exception) {
                Log.w("YoloForge", "Could not prepare question reply", e)
                toast("Antwort konnte nicht gesendet werden.")
            }
        }
    }
}

internal fun ActivityConversation.answerRejected(path: String) {
    with(this@answerRejected.owner) {
        with(this@answerRejected) {
            for (q in toolQuestions) if (path == answerPath(q)) submittedAnswers.remove(q.version())
            renderReplyControls()
            updateReplyComposer()
            request(true)
        }
    }
}
