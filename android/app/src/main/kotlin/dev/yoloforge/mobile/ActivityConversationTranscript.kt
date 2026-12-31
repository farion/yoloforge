package dev.yoloforge.mobile

import android.os.SystemClock
import android.util.Log
import android.view.View
import androidx.core.view.isEmpty
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ConversationHistory.currentTurnEnded
import dev.yoloforge.mobile.ConversationHistory.currentTurnOutcome
import dev.yoloforge.mobile.ConversationHistory.sources
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.SentSessionPrompt
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeWorkingDots.isWorking
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.TranscriptPrompt.messageId
import java.util.IdentityHashMap
import java.util.stream.Collectors
import org.json.JSONArray
import org.json.JSONObject

internal fun ActivityConversation.renderMessages() {
    if (renderSubsession()) return
    if (unifiedHistory != null) {
        renderUnifiedHistory(
            if (scroll.following) null else TranscriptAnchors.capture(messages, scroll)
        )
        return
    }
    with(this@renderMessages.owner) {
        with(this@renderMessages) {
            // Unreadable local action flags disable only those actions, never
            // the native OpenCode history.
            val localPreferences = DevicePreferences.read(owner)
            val provisional: MutableList<JSONObject> = ArrayList<JSONObject>()
            val promptMarkers: MutableMap<JSONObject?, Int?> = IdentityHashMap<JSONObject?, Int?>()
            val bluePromptCommands: MutableMap<JSONObject?, String> =
                IdentityHashMap<JSONObject?, String>()
            val archived: MutableSet<String> = HashSet<String>()
            for (row in lastMessages) {
                val id = row.value.optString("id")
                if (!id.isEmpty()) archived.add(id)
            }
            sentSessionPrompts.keys.removeAll(archived)
            sentSessionPrompts.entries.removeIf { entry ->
                val state = promptDelivery(entry.value.body!!.optString("request_id"))
                state != null && PromptDelivery.isTerminal(state.optString("actual"))
            }
            val flow = intentFlow()
            if (phaseStrip != null)
                updatePhaseTabs(
                    flow,
                    if (ticket != null) ticket
                    else if (run == null) null else flow.sessionIntent(IntentFlow.root(run)),
                )
            var pending: JSONObject? = null
            try {
                pending = vault.get("pending")
            } catch (e: Exception) {
                Log.w("YoloForge", "Could not read pending prompt", e)
            }
            val sources: MutableSet<String> =
                HashSet<String>(sources(flow, run, ticket, integrator))
            val deferred = flow.deferredManualTurn(IntentFlow.root(run))
            for (state in records(array("prompt_deliveries"))) {
                if (
                    !sources.contains(state.optString("command_id")) ||
                        PromptDelivery.isTerminal(state.optString("actual"))
                )
                    continue
                val id =
                    "msg_factory_queue_" + state.optString("prompt_request_id").replace("-", "")
                if (archived.contains(id) || sentSessionPrompts.containsKey(id)) continue
                try {
                    val names = JSONArray()
                    val attachments = state.optJSONArray("attachments")
                    if (attachments != null)
                        for (i in 0..<attachments.length()) names.put(
                            JSONObject().put("name", attachments.optString(i))
                        )
                    var body =
                        JSONObject()
                            .put("request_id", state.optString("prompt_request_id"))
                            .put("prompt", state.optString("prompt"))
                            .put("files", names)
                    val transmitting =
                        Outbox.entries(pending)
                            .mapNotNull { it.optJSONObject("body") }
                            .firstOrNull {
                                it.optString("request_id") == state.optString("prompt_request_id")
                            }
                    if (
                        transmitting != null &&
                            state.optString("prompt_request_id") ==
                                transmitting.optString("request_id")
                    )
                        body = transmitting
                    sentSessionPrompts.put(
                        id,
                        SentSessionPrompt(state.optString("command_id"), null, body),
                    )
                } catch (failure: Exception) {
                    Log.w("YoloForge", "Could not render queued prompt", failure)
                }
            }
            var awaitingRun = false
            for (entry in sentSessionPrompts.entries) {
                val sent = entry.value
                val awaitingSnapshot =
                    editor != null &&
                        editor!!.key == sent.draftKey &&
                        flow.find("commands", requireNotNull(sent.command)) == null &&
                        (sent.command != IntentFlow.field(deferred, "id"))
                awaitingRun = awaitingRun or awaitingSnapshot
                if (sources.contains(sent.command) || awaitingSnapshot) {
                    provisional.add(sent.body!!)
                    val command = flow.find("commands", sent.command!!)
                    if (direct != null) {
                        val marker =
                            if ("failed" == IntentFlow.field(command, "state")) FactoryStyle.RED
                            else if (
                                !entry.key.startsWith("msg_factory_queue_") &&
                                    IntentFlow.directPromptReceived(command)
                            )
                                FactoryStyle.BLUE
                            else FactoryStyle.MUTED
                        promptMarkers.put(sent.body, marker)
                        if (marker == FactoryStyle.BLUE)
                            bluePromptCommands.put(sent.body, requireNotNull(sent.command))
                    }
                }
            }
            if (follow && "pending" == IntentFlow.field(deferred, "state")) {
                val id = "msg_factory_" + deferred!!.optString("id").replace("-", "")
                val input =
                    if (sentSessionPrompts.containsKey(id)) sentSessionPrompts.get(id)!!.body
                    else IntentFlow.spec(deferred)
                if (input != null && !archived.contains(id)) provisional.add(input)
            }
            var preparing = preparingDirectPrompts.get(directId)
            if (reopeningPrompt != null) provisional.add(reopeningPrompt!!)
            if (preparing != null) {
                val root = IntentFlow.field(direct, "root_command_id")
                if (root.isEmpty()) {
                    provisional.add(preparing)
                    promptMarkers.put(
                        preparing,
                        if (direct!!.optBoolean("preparation_failed")) FactoryStyle.RED
                        else FactoryStyle.MUTED,
                    )
                } else {
                    preparingDirectPrompts.remove(directId)
                    if (!archived.contains(messageId(root))) {
                        rememberSentPrompt(root, null, preparing, false)
                        provisional.add(preparing)
                        val marker =
                            if (IntentFlow.directPromptReceived(flow.find("commands", root)))
                                FactoryStyle.BLUE
                            else FactoryStyle.MUTED
                        promptMarkers.put(preparing, marker)
                        if (marker == FactoryStyle.BLUE) bluePromptCommands.put(preparing, root)
                    }
                }
            }
            if (preparing != null && direct != null && direct!!.optBoolean("preparation_failed"))
                preparing = null
            val sendingPrompts =
                Outbox.entries(pending).filter { request ->
                    editor != null &&
                        editor!!.key ==
                            sessionDraftKey(
                                request.optString("base"),
                                request.optString("draft_path"),
                            )
                }
            val sending = sendingPrompts.isNotEmpty()
            for (request in sendingPrompts) {
                val body = request.optJSONObject("body")
                val delivery = body?.let { promptDelivery(it.optString("request_id")) }
                if (
                    body != null &&
                        (delivery == null ||
                            !PromptDelivery.isTerminal(delivery.optString("actual"))) &&
                        !archived.contains(
                            "msg_factory_queue_" + body.optString("request_id").replace("-", "")
                        ) &&
                        provisional.stream().noneMatch { existing ->
                            !body.optString("request_id").isEmpty() &&
                                body.optString("request_id") == existing!!.optString("request_id")
                        }
                )
                    provisional.add(body)
            }
            val composerVisible = updateActivityFooter()
            val defaultReasoning = owner.getString(R.string.reasoning_model_default)
            val model =
                if (run != null) SessionModels.details(flow.snapshot, run, defaultReasoning)
                else
                    initialOptions
                        ?.let {
                            SessionModels.initialDetails(
                                it,
                                initialModel,
                                initialReasoning,
                                defaultReasoning,
                            )
                        }
                        .orEmpty()
            var activityLabel: String
            var activityColor: Int
            var statusVisible: Boolean
            var waveVisible: Boolean
            var working: Boolean
            if (direct != null) {
                val command = IntentFlow.field(run, "id")
                val queuedFollowup =
                    sentSessionPrompts.entries.stream().anyMatch { e ->
                        e!!.key.startsWith("msg_factory_queue_") && command == e.value.command
                    }
                val ended =
                    history.finalScanComplete(command) ||
                        !queuedFollowup && currentTurnEnded(lastMessages, command)
                // Archived IDs have already been removed from sentSessionPrompts.
                var status =
                    flow.directActivity(
                        direct!!,
                        run,
                        online,
                        sending,
                        ended,
                        if (queuedFollowup) null else currentTurnOutcome(lastMessages, command),
                    )
                if (online && !sending && IntentFlow.directOpen(direct)) {
                    status =
                        IntentFlow.acceptedPromptActivity(
                            status,
                            awaitingRun ||
                                queuedFollowup ||
                                preparing != null && direct!!.isNull("current_command_id"),
                        )
                }
                activityLabel = status.label
                activityColor = status.color()
                statusVisible = true
                waveVisible = true
                working = online && (sending || !submittedAnswers.isEmpty() || status.working)
            } else {
                val startup =
                    if (
                        online &&
                            ticket != null &&
                            IntentFlow.field(ticket, "execution_command") ==
                                IntentFlow.field(run, "id")
                    )
                        flow.implementationStartupLabel(ticket)
                    else null
                activityLabel =
                    if (startup != null) startup else flow.conversationStatus(run, ticket)
                activityColor = flow.conversationColor(run, ticket)
                statusVisible = composerVisible
                working =
                    online &&
                        isWorking(
                            flow,
                            run,
                            follow,
                            pending,
                            submittedAnswers.keys,
                            sending ||
                                awaitingRun ||
                                reopeningPrompt != null ||
                                follow && "pending" == IntentFlow.field(deferred, "state"),
                        )
                waveVisible = working || composerVisible
                if (ticket != null && IntentFlow.state(ticket).pillStatus == "technical")
                    working = false
            }
            if (interruptEscape.armed(IntentFlow.field(run, "id"), SystemClock.uptimeMillis())) {
                waveVisible = false
                activityLabel = getString(R.string.open_code_interrupt_confirm)
                activityColor = FactoryStyle.PURPLE
                statusVisible = true
            }
            val placement =
                direct?.let {
                    infrastructureObservations.connections.chat(flow, it, run, activityColor)
                }
                    ?: infrastructureObservations.connections.intent(
                        flow,
                        flow.conversationIntent(run, ticket),
                        run,
                    )
            val runner =
                IntentFlow.field(flow.runner(run), "name")
                    .takeUnless { activityLabel.endsWith(": $it") }
                    .orEmpty()
            val details =
                if (direct != null || composerVisible)
                    listOf(model, runner).filter { it.isNotEmpty() }.joinToString(" · ")
                else ""
            activityRow.show(
                ConversationActivityState(
                    activityLabel,
                    activityColor,
                    details,
                    statusVisible,
                    waveVisible,
                    working,
                    if (ticket != null && activityColor != FactoryStyle.PURPLE)
                        IntentFlow.state(ticket)
                    else null,
                    ticket?.optLong("state_changed_unix_ms") ?: 0L,
                    checkoutSync = ChatCheckoutBadge.from(direct),
                    runner = placement,
                )
            )
            val key =
                (provisional.toString() +
                    "\n" +
                    provisional
                        .stream()
                        .map<Int?> { o -> promptMarkers.get(o) }
                        .collect(Collectors.toList()) +
                    "\n" +
                    array("prompt_deliveries") +
                    "\n" +
                    records(array("commands"))
                        .stream()
                        .map<String> { c ->
                            IntentFlow.field(c, "id") +
                                ":" +
                                TranscriptNativeProjection.executionFinished(c)
                        }
                        .collect(Collectors.joining(",")))
            val questionState =
                (toolQuestions.toString() +
                    "\n" +
                    submittedAnswers +
                    "\n" +
                    manualDirectActions(direct) +
                    "\n" +
                    direct?.optJSONObject("follow_ups") +
                    "\n" +
                    DirectAction.releaseDeferred(direct) +
                    "\n" +
                    toolQuestions
                        .stream()
                        .filter { q -> IntentFlow.factoryHandoff(q.row) }
                        .map<String> { q ->
                            val command = find("commands", q.command())
                            IntentFlow.factoryHandoffReceipt(
                                owner,
                                q.row,
                                command,
                                IntentFlow.factoryHandoffTransferred(
                                    command,
                                    records(array("commands")),
                                ),
                            )
                        }
                        .collect(Collectors.joining("\n")) +
                    "/" +
                    online +
                    "/" +
                    sending +
                    "/" +
                    awaitingRun +
                    "/" +
                    IntentFlow.field(direct, "queue_wait") +
                    "/" +
                    isWorking(
                        flow,
                        run,
                        follow,
                        pending,
                        submittedAnswers.keys,
                        sending || awaitingRun,
                    ))
            val newDirect = IntentFlow.directOpen(direct) && direct!!.isNull("selection")
            val writable =
                IntentFlow.factoryAgentName(IntentFlow.role(run)).isEmpty() &&
                    (direct == null || !direct!!.optBoolean("release_agent"))
            var showEmpty =
                writable &&
                    !hasOlder &&
                    !finishedIntent(ticket) &&
                    (newDirect ||
                        confirmedEmpty &&
                            IntentFlow.agent(run) &&
                            !IntentFlow.live(run) &&
                            (direct == null || IntentFlow.directOpen(direct)))
            viewport.showInitialHistory(
                online && !historyReady && !failed,
                direct,
                provisional.isNotEmpty(),
            )
            emptyArchive.setVisibility(
                if (
                    !integrator &&
                        finishedIntent(ticket) &&
                        confirmedEmpty &&
                        !hasOlder &&
                        lastMessages.isEmpty() &&
                        toolQuestions.isEmpty() &&
                        provisional.isEmpty()
                )
                    View.VISIBLE
                else View.GONE
            )
            val integration = if (integrator) intentIntegrationData(ticket) else null
            if (integrator) {
                automation = mutableListOf()
                automationKey =
                    (automation
                        .stream()
                        .map<String> { entry -> entry!!.kind + ":" + entry.value }
                        .collect(Collectors.joining("\n")) +
                        "\n" +
                        integration +
                        "/" +
                        IntentFlow.field(run, "state") +
                        "/" +
                        IntentFlow.field(ticket, "status"))
                showEmpty = false
            }
            if (toolOutput != null) toolOutput!!.refresh(lastMessages)
            if (
                lastMessages == renderedMessages &&
                    key == provisionalKey &&
                    questionState == renderedQuestions &&
                    showEmpty == renderedEmpty &&
                    automationKey == renderedAutomation &&
                    displayedPrompts == renderedPrompts
            )
                return
            renderedMessages = lastMessages
            provisionalKey = key
            renderedQuestions = questionState
            renderedEmpty = showEmpty
            renderedAutomation = automationKey
            renderedPrompts = displayedPrompts
            val readingAnchor = if (!scroll.following) transcriptAnchor() else null
            messages.removeAllViews()
            if (integrator) {
                val view = integration?.optJSONObject("timeline")
                if (view != null) {
                    if (intentMerger == null)
                        intentMerger =
                            ActivityMergerTimeline(
                                owner,
                                IntentFlow.field(ticket, "project_id"),
                                messages,
                            )
                    intentMerger!!.renderIntent(
                        view,
                        ConversationHistory.Page(
                            lastMessages,
                            hasOlder,
                            confirmedEmpty,
                            displayedPrompts,
                        ),
                    )
                } else if (IntentSessionContext.integrationPending(snapshot, ticket)) {
                    messages.addView(
                        ContentSkeleton(owner, ContentSkeleton.Kind.HISTORY),
                        android.widget.LinearLayout.LayoutParams(-1, dp(144)),
                    )
                } else {
                    intentIntegrationLabel(
                        messages,
                        if (integration == null || integration.length() == 0)
                            "Noch keine Integrator-Schritte vorhanden."
                        else "Factory aktualisieren, um Integrationsschritte im Verlauf zu sehen.",
                        FactoryStyle.MUTED,
                    )
                }
                restoreTranscriptAnchor(readingAnchor)
                return
            }
            val engineer = direct != null && direct!!.optBoolean("release_agent")
            val nativeRows = lastMessages
            val timeline =
                if (engineer) ProjectAutomation.withNativeScripts(automation, nativeRows)
                else automation
            if (nativeScriptOutput != null) nativeScriptOutput!!.refresh(timeline)
            val factoryRows: ActivityAutomationRows =
                ActivityAutomationRows(
                    this@renderMessages.owner,
                    timeline,
                    messages,
                    expandedTranscriptBlocks,
                    IntentFlow.field(if (integrator) ticket else direct, "project_id"),
                )
            val questionsBefore: MutableMap<Int, MutableList<OpenCodeQuestion>> =
                HashMap<Int, MutableList<OpenCodeQuestion>>()
            val questionsAfter: MutableMap<Int, MutableList<OpenCodeQuestion>> =
                HashMap<Int, MutableList<OpenCodeQuestion>>()
            val orderedQuestions: MutableList<OpenCodeQuestion> =
                ArrayList<OpenCodeQuestion>(toolQuestions)
            orderedQuestions.sortBy { it.row.optLong("observed_unix_ms", Long.MAX_VALUE) }
            for (q in orderedQuestions) {
                val placement = q.placement(nativeRows)
                (if (placement.before) questionsBefore else questionsAfter)
                    .computeIfAbsent(placement.index) { i -> ArrayList<OpenCodeQuestion>() }
                    .add(q)
            }
            var renderer: OpenCodeTranscript? = null
            var source: String? = null
            val latestAction =
                if (
                    online &&
                        provisional.isEmpty() &&
                        !sending &&
                        !awaitingRun &&
                        direct != null &&
                        direct!!.isNull("queue_wait")
                )
                    DirectAction.latestMessage(
                        nativeRows
                            .stream()
                            .map<JSONObject> { row -> row.value }
                            .collect(Collectors.toList())
                    )
                else -1
            for (i in nativeRows.indices) {
                val row = nativeRows.get(i)
                renderer = factoryRows.before(row, renderer)
                if (renderer == null || row.source != source) {
                    if (renderer != null) renderer.finish(false)
                    source = row.source
                    renderer =
                        OpenCodeTranscript(
                                messages,
                                IntentFlow.spec(find("commands", source)),
                                expandedTranscriptBlocks,
                                { descriptor -> owner.previewArchiveImage(descriptor) },
                                engineer,
                                toolLinks(source),
                                fileLinks(source),
                                owner.snapshot?.optJSONArray("_model_accesses"),
                                intentMcpChoices,
                            )
                            .execution(find("commands", source))
                }
                val anchored: List<OpenCodeQuestion> =
                    questionsAfter.getOrDefault(i, mutableListOf<OpenCodeQuestion>())
                renderQuestions(renderer, questionsBefore.get(i))
                val messageId = row.value.optString("id")
                val promptCommand =
                    if (direct != null && messageId == messageId(row.source)) row.source else null
                renderer.onBluePromptRendered(bluePromptLog(promptCommand))
                val answer = DirectAction.answerId(row)
                val action =
                    if (i == latestAction && manualDirectActions(direct))
                        DirectAction.fromMessage(row.value)?.takeIf {
                            it.kind == DirectAction.Kind.RELEASE
                        }
                    else null
                renderer.append(
                    row.value,
                    answer,
                    anchored,
                    displayedPrompts.get(messageId),
                    action,
                    {
                        if (manualDirectActions(direct) && action != null)
                            directRelease(direct!!, action.brief)
                    },
                    DirectAction.releaseDeferred(direct),
                    defer@{
                        val blocked = directActionBlocker(intentFlow(), "direct-defer-release-v1")
                        if (blocked != null) {
                            toast(blocked)
                            return@defer
                        }
                        val chat = direct ?: return@defer
                        val current = chat.optString("current_command_id")
                        if (current.isNotEmpty() && current != "null") {
                            write(
                                "/v1/directs/${chat.optString("id")}/defer-release",
                                newRequest().put("command_id", current),
                            )
                        }
                    },
                    defer@{
                        val blocked = directActionBlocker(intentFlow(), "direct-archive-v1")
                        if (blocked != null) toast(blocked)
                        else direct?.let { confirmChatArchive(it.optString("id")) }
                    },
                    followUp =
                        if (direct == null) null
                        else
                            link@{ offer ->
                                val created = DirectAction.created(direct, offer.key)
                                if (created != null) {
                                    return@link TranscriptActionView(
                                        owner,
                                        owner.getString(R.string.follow_up_open, created.title),
                                        {
                                            val ticket = find("tickets", created.ticket)
                                            if (ticket != null) openIntentCard(ticket)
                                            else
                                                selectedContext(
                                                    created.ticket,
                                                    null,
                                                    {
                                                        find("tickets", created.ticket)?.let {
                                                            openIntentCard(it)
                                                        }
                                                    },
                                                )
                                        },
                                        false,
                                        !offer.key.startsWith("factory-result:"),
                                    )
                                }
                                if (
                                    offer.key.startsWith("factory-result:") ||
                                        !manualDirectActions(direct)
                                )
                                    return@link null
                                val actionKey =
                                    "direct-action/$activeApiBase/${IntentFlow.field(direct, "id")}/${offer.key}"
                                val open =
                                    if (localPreferences?.getBoolean(actionKey, false) != false)
                                        null
                                    else
                                        fun() {
                                            if (!manualDirectActions(direct)) return
                                            if (online)
                                                openDirectFollowUp(direct!!, offer.key, offer.brief)
                                            else toast("Keine Verbindung zur Factory.")
                                        }
                                TranscriptActionView(owner, "Folge-Intent erstellen …", open, false)
                            },
                )
                renderQuestions(renderer, anchored)
            }
            if (renderer != null)
                renderer.finish(
                    provisional.isEmpty() &&
                        !questionsAfter.containsKey(-1) &&
                        !factoryRows.remaining()
                )
            factoryRows.rest()
            renderQuestions(OpenCodeTranscript(messages), questionsAfter.get(-1))
            for (body in provisional) {
                showSentPrompt(
                    messages,
                    body,
                    (if (direct == null) FactoryStyle.BLUE
                    else promptMarkers.getOrDefault(body, FactoryStyle.MUTED))!!,
                    bluePromptLog(bluePromptCommands.get(body)),
                )
            }
            viewport.showPromptHint(messages.isEmpty() && showEmpty)
            restoreTranscriptAnchor(readingAnchor)
        }
    }
}

internal fun ActivityConversation.renderQuestions(
    renderer: OpenCodeTranscript,
    rows: List<OpenCodeQuestion>?,
) {
    with(this@renderQuestions.owner) {
        with(this@renderQuestions) {
            if (rows == null) return
            for (q in rows) {
                if (IntentFlow.factoryHandoff(q.row)) {
                    val command = find("commands", q.command())
                    renderer.factoryControl(
                        q.id(),
                        q.row,
                        command,
                        IntentFlow.factoryHandoffTransferred(command, records(array("commands"))),
                    )
                    continue
                }
                val saved = q.row.optJSONObject("answer")
                val pending = submittedAnswers.get(q.version())
                val state = q.row.optString("state")
                val status =
                    if (pending != null) "Antwort wird übermittelt …"
                    else
                        when (state) {
                            "answered" -> "Beantwortet"
                            "answer_queued" -> "Antwort gespeichert – wartet auf OpenCode"
                            "unknown" -> "Wartet auf OpenCode-Rückmeldung zur Antwort"
                            "rejected" -> "Antwort nicht angenommen – beantworte die Frage erneut."
                            else -> ""
                        }
                renderer.question(
                    q.id(),
                    q.text(),
                    q.answerText(if (pending == null) saved else pending),
                    status,
                    q.automaticAnswerDetails(),
                )
            }
        }
    }
}
