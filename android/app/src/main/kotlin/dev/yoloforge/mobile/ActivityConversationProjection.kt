package dev.yoloforge.mobile

import androidx.core.view.isEmpty

import android.content.Intent
import android.provider.Settings
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ConversationHistory.currentTurnEnded
import dev.yoloforge.mobile.ConversationHistory.sources
import dev.yoloforge.mobile.DirectOptions
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.PhaseStatus
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.MainActivity.Companion.DISCUSSION_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.IMPLEMENTATION_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.MANUAL_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.intentPrompt
import dev.yoloforge.mobile.MainActivity.Companion.questionOpen
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.TranscriptAnchors.restore
import dev.yoloforge.mobile.Updates.latest
import java.util.function.BooleanSupplier
import java.util.function.Consumer
import java.util.function.Predicate
import java.util.stream.Collectors
import org.json.JSONObject

internal fun ActivityConversation.restoreTranscriptAnchor(anchor: TranscriptAnchors.Anchor?) {
    with(this@restoreTranscriptAnchor.owner) {
        with(this@restoreTranscriptAnchor) {
            if (anchor == null) return
            restore(
                messages,
                scroll,
                anchor,
                BooleanSupplier { liveConversation == this },
                Consumer { applied -> })

        }
    }
}

internal fun ActivityConversation.scrollToEnd() {
    with(this@scrollToEnd.owner) {
        with(this@scrollToEnd) {
            scroll.jumpToEnd()

        }
    }
}

internal fun ActivityConversation.connectionChanged() {
    with(this@connectionChanged.owner) {
        with(this@connectionChanged) {
            updateOlderLink()
            update(IntentFlow(snapshot), run, ticket, direct)
            if (online) requestSnapshot()

        }
    }
}

internal fun ActivityConversation.update(
    flow: IntentFlow,
    latest: JSONObject?,
    currentTicket: JSONObject?,
    currentDirect: JSONObject?
) {
    if (unifiedHistory != null) { updateUnifiedHistory(flow, latest, currentTicket); return }
    with(this@update.owner) {
        with(this@update) {
            if (!compatibleIntentSnapshot(true)) return
            if (IntentFlow.field(run, "id") != IntentFlow.field(latest, "id")) {
                confirmedEmpty = false
                historyReady = false
                hasOlder = false
                failed = false
                lastMessages = mutableListOf<ConversationHistory.Message>()
                displayedPrompts = mapOf<String, TranscriptPrompt.Metadata>()
                renderedMessages = mutableListOf<ConversationHistory.Message>()
                renderedQuestions = null
                messages.removeAllViews()
                updateOlderLink()
                viewport.showLoading(online)
            }
            run = latest
            ticket = currentTicket
            direct = currentDirect
            if (decisionCloseAction != null) decisionCloseAction!!.setVisibility(View.GONE)
            handoffLink?.visibility = View.GONE
            if (directId == null) {
                val passive = showingOrchestrator() || intentPane == IntentPane.INTENT
                transcript.setVisibility(
                    if (!passive && !integrator && run == null && reopeningPrompt == null && !IntentFlow.permits(
                            ticket,
                            "reopen"
                        )
                    ) View.GONE else View.VISIBLE
                )
                val status = flow.conversationStatus(run, ticket)
                val namedIntent =
                    if (ticket != null) ticket else if (run == null) null else flow.sessionIntent(
                        IntentFlow.root(run)
                    )
                val startup =
                    if (online && namedIntent != null) flow.implementationStartupLabel(namedIntent) else null
                val starting = startup != null && startup == status
                val headerActivity =
                    if (starting) PhaseStatus.WORKING else if (namedIntent != null &&
                        IntentFlow.state(namedIntent).pillStatus == "working"
                    )
                        flow.headerActivity(
                            namedIntent,
                            online,
                            Predicate { command -> this.phaseTurnEnded(command) })
                    else
                        null
                bindIntentAcceptButton(titleAccept!!, flow, namedIntent)
                val title =
                    if (namedIntent == null) (if (run != null) sessionTitle(run!!) else "OpenCode") else IntentFlow.field(
                        namedIntent,
                        "intent_title"
                    )
                if (phaseStrip != null) updatePhaseTabs(flow, namedIntent)
                val clarifications: MutableList<JSONObject> =
                    if (finishedIntent(namedIntent) || intentPane != IntentPane.INTENT) mutableListOf<JSONObject>() else flow.intentClarifications(
                        namedIntent
                    )
                val followupStatus = if (reopeningImplementation && reopeningRevision > 0)
                    IntentFlow.implementationFollowupStatus(ticket, reopeningRevision)
                else
                    ""
                val key = online.toString() + "/" + loadingIntentContext + "/" + IntentFlow.field(
                    ticket,
                    "revision"
                ) + "/" + (if (run == null) "waiting" else "session") + "\n" + title + "\n" + status + "/" + headerActivity + "\n" + followupStatus + "\n" +
                        IntentFlow.field(namedIntent, "id") + "\n" + IntentFlow.field(
                    namedIntent,
                    "intent_title_requested_unix_ms"
                ) +
                        clarifications
                if (key != infoKey) {
                    infoKey = key
                    info!!.removeAllViews()
                    clarificationDrafts.forEach(Consumer { obj -> obj!!.run() })
                    inlineDrafts.removeAll(clarificationDrafts)
                    clarificationDrafts.clear()
                    if (namedIntent != null) {
                        bindIntentTitle(screenHeading!!, namedIntent, true)
                        if (headerActivity == null) titleStatus!!.showIntent(status, namedIntent)
                        else titleStatus!!.show(
                            if (headerActivity == PhaseStatus.WORKING) status else getString(headerActivity.label),
                            headerActivity.color, headerActivity.icon)
                    } else {
                        titleStatus!!.hide()
                        screenHeading!!.setTag(null)
                        screenHeading.show(getString(R.string.opencode_name), null)
                        collectionContent(info!!, listOf(title, status)) {
                            ConversationIdentityScreen(title, status, flow.conversationColor(run, ticket))
                        }
                    }
                    if (run == null && !integrator && !passive) {
                        val hint = if (implementationRevision >= 0) "Umsetzung eingereiht. Warte auf die Implementer-Session …"
                            else if (loadingIntentContext) "OpenCode-Verlauf wird geladen …"
                            else "Für diesen Intent gibt es noch keine OpenCode-Session."
                        collectionContent(info!!, listOf(hint)) { IntentLiteralScreen(hint, FactoryStyle.MUTED) }
                    }
                    if (!followupStatus.isEmpty()) collectionContent(info!!, listOf(followupStatus)) {
                        IntentLiteralScreen(followupStatus, FactoryStyle.MUTED)
                    }
                    val start = inlineDrafts.size
                    for (question in clarifications) inlineQuestion(question, info!!)
                    clarificationDrafts.addAll(inlineDrafts.subList(start, inlineDrafts.size))
                    info!!.setVisibility(if (info!!.isEmpty()) View.GONE else View.VISIBLE)
                }
                if (passive) {
                    controls = null
                    updateFactoryNotice("")
                    updateEditor(null, null, null)
                    if (extraAction != null) extraAction!!.setVisibility(View.GONE)
                    questions.setVisibility(View.GONE)
                    updateQuestionTool(flow, mutableListOf<JSONObject>())
                    renderPassive()
                    return
                }
                if (run == null) {
                    controls = null
                    updateFactoryNotice(if (integrator) "Integrator" else "")
                    val path: String? = if (integrator) null else if (reopeningRevision > 0)
                        (if (reopeningImplementation) implementationPromptPath(ticket) else discussionPromptPath(
                            ticket
                        ))
                    else
                        if (ticket != null && IntentFlow.state(ticket) == IntentState.DiscussionClosed && IntentFlow.permits(
                                ticket,
                                "reopen"
                            )
                            && flow.supports("intent-discussion-prompt-v1")
                        ) discussionPromptPath(ticket) else null
                    updateEditor(
                        path,
                        path,
                        if (reopeningRevision > 0) reopeningBlocker() else discussionPromptBlocker(
                            flow
                        )
                    )
                    if (extraAction != null) extraAction!!.setVisibility(View.GONE)
                    questions.setVisibility(View.GONE)
                    updateQuestionTool(flow, mutableListOf<JSONObject>())
                    return
                }
                questions.setVisibility(View.VISIBLE)
                openRun = run!!.optString("id")
                controls = sessionControls(flow, run, ticket)
                val root = IntentFlow.root(run)
                val blocked = controls!!.blocked
                val path =
                    if (reopeningRevision > 0 && editor != null) editor!!.path else controls!!.path
                val draftPath =
                    if (path != null && (path.endsWith(DISCUSSION_PROMPT) || path.endsWith(
                            IMPLEMENTATION_PROMPT
                        ))
                    ) path else "/v1/commands/" + root + MANUAL_PROMPT
                updateFactoryNotice(IntentFlow.factoryAgentName(IntentFlow.role(run)))
                updateEditor(
                    draftPath,
                    if (factoryNotice == null) path else null,
                    if (reopeningRevision > 0) reopeningBlocker() else blocked
                )
                if (controls!!.discussion != null && IntentFlow.permits(
                        controls!!.discussion,
                        "implement"
                    )
                ) {
                    extraAction(
                        "Umsetzung einreihen",
                        controls!!.discussionBlocked,
                        Runnable { discussion(controls!!.discussion, "implement") })
                    if (decisionCloseAction == null) {
                        decisionCloseAction = ConversationActionView(owner)
                        addControl(extra, decisionCloseAction, false)
                    }
                    decisionCloseAction!!.setVisibility(View.VISIBLE)
                    decisionCloseAction!!.show("Ohne Umsetzung abschließen", controls!!.discussionBlocked, Runnable {
                        discussion(
                            controls!!.discussion,
                            "close"
                        )
                    })
                } else if (controls!!.takeOver) extraAction(
                    "Session übernehmen",
                    if (online) null else "Keine Verbindung zur Factory.",
                    Runnable { setManual(root, true) })
                else {
                    extraAction?.visibility = View.GONE
                    if (controls!!.showHandoffLink(sessionWriteBlocker())) {
                        if (handoffLink == null) {
                            handoffLink = ConversationActionView(owner, link = true)
                            surface!!.addView(handoffLink, LinearLayout.LayoutParams(-1, -2))
                        }
                        handoffLink!!.visibility = View.VISIBLE
                        handoffLink!!.show("An Factory übergeben", null, Runnable {
                            if (sessionWriteBlocker() == null) setManual(root, false)
                        })
                    }
                }
            } else if (directId != null && direct != null) updateDirect(flow)
            val full = resolvedQuestions(flow)
            val open: MutableList<JSONObject> = full.stream().filter { q ->
                !finishedIntent(ticket) && (RunPhase.of(run) == RunPhase.ORCHESTRATOR && ticket != null
                        || IntentFlow.field(
                    flow.latestRun(IntentFlow.root(run)),
                    "id"
                ) == IntentFlow.field(run, "id"))
                        && IntentFlow.field(run, "id") == q!!.optString("command_id")
                        && !IntentFlow.intentClarification(
                    q,
                    if (ticket != null) ticket else flow.sessionIntent(IntentFlow.root(run))
                ) &&
                        (questionOpen(q) || IntentFlow.answerQueued(q) || "unknown" == q.optString(
                            "state"
                        ))
            }
                .collect(Collectors.toList())
            updateQuestionTool(flow, open)
            open.removeIf { q -> OpenCodeQuestion.Companion.from(q) != null }
            val intentSources: MutableSet<String> =
                HashSet<String>(sources(flow, run, ticket, integrator))
            intentSources.add(IntentFlow.field(run, "id"))
            for (q in ChatIntent.Companion.savedResults(
                full,
                flow.list("questions"),
                intentSources
            )) {
                open.removeIf { row -> row!!.optString("id") == q.optString("id") }
                open.add(q)
            }
            updateInlineQuestions(open)

        }
    }
}

internal fun ActivityConversation.updateInlineQuestions(open: List<JSONObject>) {
    with(owner) {
        val key = open.toString()
        if (key == questionKey) return
        questionKey = key
        questionDrafts.forEach { it.run() }
        inlineDrafts.removeAll(questionDrafts)
        questionDrafts.clear()
        questions.removeAllViews()
        val start = inlineDrafts.size
        for (q in open) inlineQuestion(q, questions)
        questionDrafts.addAll(inlineDrafts.subList(start, inlineDrafts.size))
    }
}

internal fun ActivityConversation.showingOrchestrator(): Boolean {
    with(this@showingOrchestrator.owner) {
        with(this@showingOrchestrator) {
            return intentPane == IntentPane.ORCHESTRATOR || intentPane == IntentPane.SESSION && !integrator && ticket != null && reopeningRevision == 0L && (run == null || RunPhase.of(
                run
            ) == RunPhase.ORCHESTRATOR)

        }
    }
}

internal fun ActivityConversation.renderPassive() {
    with(this@renderPassive.owner) {
        with(this@renderPassive) {
            val details = intentPane == IntentPane.INTENT
            viewport.showPromptHint(false)
            viewport.showLoading(!details && online && integrationLogReadAt == 0L && intentReadError.isEmpty())
            var recovery: IntentRecovery? = null
            var blockerDetail = ""
            if (details) {
                val flow = IntentFlow(snapshot)
                recovery = IntentRecovery.Companion.resolve(
                    flow,
                    ticket,
                    online,
                    Predicate { problem -> flow.problemOpen(problem) })
                if (IntentFlow.intentHasBlocker(ticket) && (recovery == null || IntentFlow.field(
                        recovery.problem(),
                        "reason"
                    ).isBlank())
                ) {
                    blockerDetail = flow.intentBlockerDetail(ticket)
                    if (blockerDetail.isEmpty() && IntentFlow.state(ticket) != IntentState.RecoveryQueued && flow.intentClarifications(
                            ticket
                        ).isEmpty() && !loadingIntentContext
                    ) blockerDetail = getString(R.string.intent_blocked_without_error_details)
                }
            }
            val key = details.toString() + "/" + online + "/" + IntentFlow.field(
                ticket,
                "revision"
            ) + "/" + intentReadError + "/" +
                    (if (details)
                        (IntentFlow.field(intentPayload, "revision") + "/" + IntentFlow.field(
                            intentSettings,
                            "revision"
                        ) + "/" + intentSettingsUnavailable
                                + "/" + intentMcpChoices
                                + "\n" + blockerDetail + "\n" + (if (recovery == null) "" else recovery.renderKey()))
                    else
                        (integrationLogReadAt > 0).toString() + "/" + integrationLogVersion + "/" + (integrationLog.isEmpty() && inFlight))
            if (key == passiveRenderKey) return
            passiveRenderKey = key
            messages.removeAllViews()
            if (details) {
                if (!blockerDetail.isEmpty()) intentIntegrationLabel(
                    messages,
                    blockerDetail,
                    FactoryStyle.RED
                )
                if (recovery != null) renderIntentRecovery(messages, recovery, ticket!!)
                intentIntegrationLabel(messages, "Prompt", FactoryStyle.TEXT)
                intentDetailBlankLine(messages)
                if (intentPayload != null && intentPayload!!.optLong("revision") >= ticket!!.optLong(
                        "revision"
                    )
                ) {
                    promptImageThumbnails(
                        messages,
                        records(intentPayload!!.optJSONArray("images")),
                        true
                    )
                    val names: MutableList<String> = ArrayList<String>()
                    for (file in records(intentPayload!!.optJSONArray("files"))) names.add(
                        file.optString(
                            "name"
                        )
                    )
                    val prompt: String = intentPrompt(intentPayload!!)
                    val attachments = java.lang.String.join("\n", names)
                    OpenCodeTranscript(messages).submittedPrompt(
                        prompt + (if (prompt!!.isEmpty() || attachments.isEmpty()) "" else "\n") + attachments,
                        FactoryStyle.BLUE
                    )
                } else if (intentReadError.isEmpty()) intentIntegrationLabel(
                    messages,
                    if (online) "Prompt wird geladen …" else "Offline",
                    FactoryStyle.MUTED
                )
                intentDetailBlankLine(messages)
                intentIntegrationLabel(messages, "Settings", FactoryStyle.TEXT)
                intentDetailBlankLine(messages)
                intentIntegrationLabel(
                    messages,
                    "Runner: " + intentRunnerLabel(IntentFlow.field(ticket, "requested_runner")),
                    FactoryStyle.MUTED
                )
                if (intentSettings != null && intentSettings!!.optLong("revision") >= ticket!!.optLong(
                        "revision"
                    )
                ) {
                    val models = IntentFlow.child(intentSettings, "models")
                    val override =
                        intentModel(IntentFlow.child(models, "implementer_override"), "access_id")
                    val resolved = intentModel(IntentFlow.child(models, "implementer"), "access_id")
                    intentIntegrationLabel(
                        messages,
                        "Modell: " + (if (!override.isEmpty()) override else if (resolved.isEmpty()) "Default" else "Default (" + resolved + ")"),
                        FactoryStyle.MUTED
                    )
                    intentDetailToggle(
                        messages,
                        "Grill me",
                        intentSettings!!.optBoolean("grill_me")
                    )
                    intentDetailToggle(
                        messages,
                        "Projektwissen",
                        intentSettings!!.optBoolean("include_project_knowledge")
                    )
                    val mcps: List<String> = DirectOptions.Companion.mcpNames(
                        intentSettings!!.optJSONArray("local_mcps"),
                        intentMcpChoices
                    )
                    intentIntegrationLabel(
                        messages,
                        "MCPs: " + (if (mcps.isEmpty()) "Keine" else java.lang.String.join(
                            ", ",
                            mcps
                        )),
                        FactoryStyle.MUTED
                    )
                } else if (intentReadError.isEmpty()) {
                    intentIntegrationLabel(
                        messages,
                        if (intentSettingsUnavailable) getString(R.string.intent_settings_update_factory) else if (online) "Settings werden geladen …" else "Offline",
                        FactoryStyle.MUTED
                    )
                }
            } else {
                integrationLog.entries.stream()
                    .sorted(compareBy { it.key })
                    .forEach { entry ->
                        intentLogRow(
                            messages,
                            entry!!.value!!,
                            expandedTranscriptBlocks
                        )
                    }
                if (integrationLog.isEmpty() && intentReadError.isEmpty() && (!online || integrationLogReadAt > 0)) intentIntegrationLabel(
                    messages,
                    if (!online) "Offline" else "Noch keine Einträge.",
                    FactoryStyle.MUTED
                )
            }
            if (!intentReadError.isEmpty()) {
                intentIntegrationLabel(messages, intentReadError, FactoryStyle.RED)
            }
            if (!intentReadError.isEmpty() || (details && intentSettingsUnavailable)) {
                val retry = ConversationActionView(owner)
                retry.show("Erneut versuchen", if (online) null else "Keine Verbindung zur Factory.", Runnable { request(true) })
                messages.addView(retry)
            }

        }
    }
}

internal fun ActivityConversation.phaseTurnEnded(command: JSONObject?): Boolean {
    with(this@phaseTurnEnded.owner) {
        with(this@phaseTurnEnded) {
            val id = IntentFlow.field(command, "id")
            return history.finalScanComplete(id) || currentTurnEnded(lastMessages, id)

        }
    }
}
