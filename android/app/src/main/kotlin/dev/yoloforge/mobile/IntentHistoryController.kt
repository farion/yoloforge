package dev.yoloforge.mobile

import android.view.View
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import org.json.JSONArray
import org.json.JSONObject

internal class IntentHistoryState {
    val reader = ConversationArchiveReader(readPrompts = true, unified = true)
    val commands = linkedMapOf<String, JSONObject>()
    val inputs = sortedMapOf<Long, JSONObject>()
    val events = sortedMapOf<Long, JSONObject>()
    var details = IntentHistoryDetails()
    var page: ConversationHistory.Page? = null
    var restoring = false
    var questions = JSONArray()
    private var pending: MutableList<Pair<String, JSONObject>>? = null

    fun beginDocument() {
        pending = mutableListOf()
    }

    fun cancelDocument() {
        pending = null
    }

    fun archiveChanged(id: String, archive: JSONObject) {
        val queue = pending
        if (queue != null) {
            queue.add(id to archive)
        } else if (reader.hasSource(id)) {
            reader.push(id, archive)
            page = reader.cached()
        }
    }

    fun publish(document: ConversationHistory.Page) {
        val updates = pending.orEmpty()
        pending = null
        for ((id, archive) in updates) reader.push(id, archive)
        page = if (updates.isEmpty()) document else reader.cached() ?: document
    }
}

internal fun ActivityConversation.updateUnifiedHistory(
    flow: IntentFlow,
    current: JSONObject?,
    intent: JSONObject?,
) {
    val execution =
        IntentHistoryProjection.currentCommand(unifiedHistory?.commands.orEmpty(), current)
    run = execution
    selected = execution?.optString("id")
    ticket = intent
    if (intent == null) return
    with(owner) {
        bindIntentTitle(screenHeading, intent, true)
        val presentation = flow.presentation(intent)
        val model =
            SessionModels.details(
                flow.snapshot,
                execution,
                getString(R.string.reasoning_model_default),
            )
        val runner = IntentFlow.field(flow.runner(execution), "name")
        val details = listOf(model, runner).filter { it.isNotEmpty() }.joinToString(" · ")
        val pending = vault.get("pending")
        val sending =
            online &&
                Outbox.entries(pending).any {
                    IntentHistoryProjection.promptTarget(
                        it.optString("path"),
                        intent.optString("id"),
                        unifiedHistory?.commands.orEmpty().values,
                    )
                } || submittedAnswers.isNotEmpty()
        val native = unifiedHistory?.page?.messages.orEmpty()
        val outcome =
            if (sending || IntentFlow.phase(execution) == "finalizing") null
            else ConversationHistory.currentTurnOutcome(native, IntentFlow.field(execution, "id"))
        val ended = outcome != null
        val active =
            online &&
                presentation.state.pillStatus == "working" &&
                !ended &&
                OpenCodeWorkingDots.isWorking(
                    flow,
                    execution,
                    true,
                    pending,
                    submittedAnswers.keys,
                    sending,
                )
        val placement = infrastructureObservations.connections.intent(flow, intent)
        titleStatus?.showIntent(presentation, placement)
        activityRow.show(
            ConversationActivityState(
                presentation.label,
                presentation.color,
                if (sending) getString(R.string.prompt_transferring) + " · " + details else details,
                true,
                true,
                active,
                presentation.state,
                presentation.since,
                runner = placement,
            )
        )
        transcript.visibility = View.VISIBLE
        updateUnifiedComposer()
    }
}

internal fun ActivityConversation.updateUnifiedComposer() {
    if (navigation.selected != null) {
        updateSubsessionComposer()
        return
    }
    val state = unifiedHistory ?: return
    val intent = ticket ?: return
    with(owner) {
        val id = intent.optString("id")
        val phase = IntentFlow.state(intent)
        val mode = IntentHistoryPolicy.mode(phase)
        val current =
            IntentHistoryProjection.currentCommand(
                state.commands,
                state.commands[intent.optString("execution_command")] ?: run,
            )
        val path =
            when (mode) {
                IntentHistoryPolicy.Mode.REWORK -> "/v1/tasks/$id/implementation-prompt"
                IntentHistoryPolicy.Mode.DISCUSSION ->
                    if (phase.lifecycle == "done") "/v1/tasks/$id/discussion-prompt"
                    else
                        current
                            ?.takeIf {
                                IntentFlow.discussion(it) && it.optString("kind") == "run_agent"
                            }
                            ?.let {
                                if (intentFlow().nativePromptQueue(it))
                                    "/v1/commands/${IntentFlow.root(it)}/queued-prompt"
                                else "/v1/commands/${IntentFlow.root(it)}/manual-prompt"
                            } ?: "/v1/tasks/$id/inputs"
                else -> "/v1/tasks/$id/inputs"
            }
        val flow = intentFlow()
        val openQuestions =
            IntentHistoryProjection.replyQuestions(state.commands.keys, resolvedQuestions(flow))
                .filter { navigation.mainSession.isBlank() || navigation.acceptsQuestion(it) }
                .toMutableList()
        val blocked =
            if (!online) "Keine Verbindung zur Factory."
            else if (openQuestions.isNotEmpty()) "Antwort benötigt"
            else
                when (mode) {
                    IntentHistoryPolicy.Mode.LOCKED ->
                        "Senden ist während Review und Integration gesperrt."
                    IntentHistoryPolicy.Mode.ANSWER -> "Antwort benötigt"
                    else -> sessionWriteBlocker()
                }
        // The draft key belongs to the Intent, not the current native session.
        updateEditor("/v1/tasks/$id/inputs", path, blocked)
        // Native question identities remain the normal reply controller's input.
        val clarifications = flow.intentClarifications(intent)
        if (openQuestions.any { OpenCodeQuestion.from(it) != null } || reply != null) {
            updateQuestionTool(flow, openQuestions)
        }
        updateInlineQuestions(
            (openQuestions.filter(OpenCodeQuestion::allowsInlineAnswer) + clarifications)
                .distinctBy { it.optString("id") }
        )
        editor?.let {
            it.intentSession = true
            it.intentImplementation = mode == IntentHistoryPolicy.Mode.INTERJECT
            it.intentLabel = intentHistoryPromptLabel(mode)
            it.intentMode = mode
            it.intentInput = path.endsWith("/inputs")
            if (reply == null) it.action(intentHistoryPromptLabel(mode), blocked, false)
        }
        updateActivityFooter()
    }
}

internal fun ActivityConversation.requestUnifiedHistory(force: Boolean) {
    val state = unifiedHistory ?: return
    val intent = ticket ?: return
    with(owner) {
        if (liveConversation !== this@requestUnifiedHistory || !foreground) return
        stop()
        if (inFlight) {
            forceNext = forceNext || force
            return
        }
        inFlight = true
        forceNext = false
        snapshotNext = false
        val id = intent.optString("id")
        val firstContext = !historyReady
        if (firstContext) {
            state.beginDocument()
            viewport.showLoading(true)
        }
        val oldCommands =
            if (firstContext) emptyMap()
            else
                IntentHistoryProjection.mergeCommands(
                    intentFlow().runs(intent).associateBy { it.optString("id") },
                    state.commands.values.toList(),
                )
        val oldQuestions = state.questions
        val oldDetails = state.details
        val lastInput = if (state.inputs.isEmpty()) 0L else state.inputs.lastKey()
        val lastEvent = if (state.events.isEmpty()) 0L else state.events.lastKey()
        reads.submit {
            try {
                val client = api()
                val read = client.intentHistoryRead(id, firstContext, lastInput, lastEvent)
                val document = read.document
                val context = read.context
                val commands =
                    IntentHistoryProjection.mergeCommands(
                        if (document == null) oldCommands else emptyMap(),
                        IntentFlow.records(context.optJSONArray("commands")),
                    )
                val ordered =
                    commands.values.sortedWith(
                        compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") })
                    )
                val sources =
                    ordered
                        .filter {
                            it.optString("kind") == "run_agent" &&
                                it.optString("state") != "pending"
                        }
                        .map { it.optString("id") }
                val page =
                    if (document != null)
                        state.reader.document(
                            client,
                            sources,
                            document.getJSONObject("archives"),
                            commands.values.toList(),
                        )
                    else
                        state.reader.read(
                            client,
                            sources,
                            force,
                            context.getJSONObject("intent").optString("execution_command"),
                        )
                val details =
                    if (document != null)
                        IntentHistoryDetails(
                            document.getJSONObject("payload"),
                            document.getJSONObject("settings"),
                            oldDetails.mcps,
                        )
                    else
                        oldDetails.refresh(
                            context.getJSONObject("intent").optLong("revision"),
                            force,
                            { client.request("GET", "/v1/tasks/$id", null) },
                            { client.optionalObject("/v1/tasks/$id/settings") },
                            { client.array("/v1/mcp/local/choices") },
                        )
                val inputs = IntentFlow.records(read.inputs.getJSONArray("entries"))
                val events = IntentFlow.records(read.events.getJSONArray("entries"))
                val incoming = context.getJSONArray("questions")
                val questions =
                    if (document != null) incoming
                    else IntentSessionContext.merge(oldQuestions, incoming)
                val fullQuestions = IntentFlow.records(questions)
                val navigationRoot =
                    IntentFlow.root(
                        commands[context.getJSONObject("intent").optString("execution_command")]
                    )
                ui {
                    if (liveConversation !== this@requestUnifiedHistory || !foreground) {
                        if (liveConversation === this@requestUnifiedHistory) state.cancelDocument()
                        inFlight = false
                        return@ui
                    }
                    val initial = !historyReady
                    val anchor = if (scroll.following) null else scroll.capture()
                    state.commands.clear()
                    ordered.associateByTo(state.commands) { it.getString("id") }
                    state.details = details
                    if (document != null) {
                        state.inputs.clear()
                        state.events.clear()
                    }
                    state.publish(page)
                    inputs.forEach { state.inputs[it.optLong("sequence")] = it }
                    events.forEach { state.events[it.optLong("sequence")] = it }
                    val fresh = context.getJSONObject("intent")
                    setSnapshot(
                        IntentHistoryProjection.applyContext(
                            snapshot,
                            context,
                            intentFlow().find("tickets", id),
                        )
                    )
                    loadedView?.observeIntent(fresh)
                    ticket =
                        if ((ticket?.optLong("revision") ?: 0L) > fresh.optLong("revision")) ticket
                        else fresh
                    val shownTicket = requireNotNull(ticket)
                    run = commands[shownTicket.optString("execution_command")]
                    state.questions = questions
                    displayedQuestions = fullQuestions
                    intentReadError = ""
                    renderUnifiedHistory(anchor)
                    updateUnifiedHistory(intentFlow(), run, shownTicket)
                    historyReady = true
                    if (initial) restoreSavedViewport()
                    if (initial) viewport.showPreparedHistory() else viewport.showLoading(false)
                    hasOlder = page.hasOlder
                    completeHistoryRead()
                    if (navigationRoot.isNotBlank()) readNavigationPage(navigationRoot)
                }
            } catch (failure: Exception) {
                ui {
                    if (liveConversation === this@requestUnifiedHistory) state.cancelDocument()
                    if (liveConversation !== this@requestUnifiedHistory || !foreground) {
                        inFlight = false
                        return@ui
                    }
                    intentReadError =
                        failure.message ?: "Intent-Verlauf konnte nicht geladen werden."
                    viewport.showLoading(false)
                    toast(intentReadError)
                    if (historyReady) {
                        renderUnifiedHistory(if (scroll.following) null else scroll.capture())
                        completeHistoryRead()
                        return@ui
                    }
                    messages.begin()
                    intentIntegrationLabel(messages, intentReadError, FactoryStyle.RED)
                    val retry = ConversationActionView(this)
                    retry.show(
                        "Erneut versuchen",
                        if (online) null else "Keine Verbindung zur Factory.",
                        action = { requestUnifiedHistory(true) },
                    )
                    messages.addView(retry)
                    scroll.publish(messages)
                    completeHistoryRead()
                }
            }
        }
    }
}

internal fun ActivityConversation.renderUnifiedHistory(anchor: TranscriptAnchors.Anchor?) {
    if (renderSubsession()) return
    val state = unifiedHistory ?: return
    val page = state.page ?: return
    with(owner) {
        state.restoring = true
        messages.begin()
        ticket?.let { intent ->
            val support = intentSupport(intent)
            if (support.recovery != null || support.blockerDetail.isNotEmpty())
                messages.defer("intent-support", intent to support) {
                    column().also { renderIntentSupport(it, intent, support) }
                }
        }
        for (error in state.details.errors.values) intentIntegrationLabel(
            messages,
            error,
            FactoryStyle.RED,
        )
        if (intentReadError.isNotEmpty())
            intentIntegrationLabel(messages, intentReadError, FactoryStyle.RED)
        if (state.details.errors.isNotEmpty() || intentReadError.isNotEmpty()) {
            val retry = ConversationActionView(this)
            retry.show(
                "Erneut versuchen",
                if (online) null else "Keine Verbindung zur Factory.",
                action = { requestUnifiedHistory(true) },
            )
            messages.addView(retry)
        }
        val owned = IntentHistoryProjection.ownedMessages(state.commands, page.messages)
        toolOutput?.refresh(owned)
        fun factory(
            key: String,
            text: String,
            receipt: Boolean = false,
            level: String = "",
            target: String? = null,
        ) {
            val color =
                when (level) {
                    "error" -> FactoryStyle.RED
                    "warning" -> FactoryStyle.AMBER
                    "user_action" -> FactoryStyle.PURPLE
                    else -> if (receipt) FactoryStyle.MUTED else FactoryStyle.PETROL
                }
            messages.defer(key, listOf(text, receipt, color, target)) {
                IntentHistoryActivityView(
                        this,
                        text,
                        receipt,
                        color,
                        open = target?.let { { scrollToLoadedIntentRow(it) } },
                    )
                    .apply { tag = key }
            }
        }
        val commands = state.commands.values.toList()
        state.details.payload?.let { payload ->
            messages.defer("intent-order", R.string.intent_history_order) {
                IntentHistoryActivityView(
                        this,
                        getString(R.string.intent_history_order),
                        color = FactoryStyle.MUTED,
                        orderHeader = true,
                    )
                    .apply { tag = "intent-order" }
            }
            val renderer = OpenCodeTranscript(messages)
            renderer.submittedPrompt(
                IntentText.prompt(payload),
                FactoryStyle.BLUE,
                SubmittedPromptContent.create(
                    IntentFlow.records(payload.optJSONArray("images")),
                    IntentFlow.records(payload.optJSONArray("files")).map { it.optString("name") },
                    null,
                    null,
                ),
                key = "intent-order-body",
            )
            renderer.finish()
        }
        ticket?.let { intent ->
            val details = state.details
            messages.defer(
                "intent-settings",
                listOf(intent, details, online, infrastructureObservations.connections),
            ) {
                column().also {
                    renderIntentSettings(
                        it,
                        intent,
                        details.settings,
                        details.settingsUnavailable,
                        details.mcps,
                    )
                }
            }
        }
        val nativeIds = page.messages.map { it.value.optString("id") }.toSet()
        val blocks = IntentHistoryProjection.sections(commands).toMutableList()
        val visibleEvents = state.events.values
        val reviewTargets = TranscriptReviewNavigation.targets(visibleEvents, owned, state.commands)
        commands.forEachIndexed { n, c ->
            if (
                c.optString("kind") != "run_agent" &&
                    !c.isNull("result") &&
                    !IntentHistoryProjection.workspaceErrorShown(visibleEvents, c)
            ) {
                val at =
                    IntentHistoryProjection.completionTime(state.events.values, c)
                        ?: commands.getOrNull(n + 1)?.optLong("created_unix_ms")
                        ?: Long.MAX_VALUE
                blocks +=
                    IntentHistoryProjection.Fact(
                        at,
                        3,
                        n.toLong(),
                        "intent-result/${c.optString("id")}",
                        entry = c.getJSONObject("result"),
                        source = c.optString("id"),
                    )
            }
        }
        visibleEvents.forEach {
            blocks +=
                IntentHistoryProjection.Fact(
                    it.optLong("created_unix_ms"),
                    1,
                    it.optLong("sequence"),
                    "intent-event/${it.optLong("sequence")}",
                    entry = it,
                    source = it.optString("command_id").takeIf(String::isNotEmpty),
                )
        }
        val receipts = mutableMapOf<String, JSONObject>()
        state.inputs.values.forEach {
            val messageId = IntentHistoryProjection.inputMessageId(it.optString("request_id"))
            if (messageId in nativeIds) receipts[messageId] = it
            else {
                blocks +=
                    IntentHistoryProjection.Fact(
                        if (it.isNull("delivered_unix_ms")) it.optLong("accepted_unix_ms")
                        else it.optLong("delivered_unix_ms"),
                        2,
                        it.optLong("sequence"),
                        "intent-input/${it.optString("request_id")}",
                        entry = it,
                        source = it.optString("command_id").takeIf(String::isNotEmpty),
                    )
            }
        }
        val labels = intentHistorySectionLabels(commands)
        val questions = displayedQuestions.orEmpty().map(OpenCodeQuestion::forHistory)
        var renderer: OpenCodeTranscript? = null
        var source: String? = null
        for (row in IntentHistoryProjection.merge(owned, blocks, questions)) {
            val nextSource = row.question?.command() ?: row.native?.source
            if (nextSource != null) {
                if (renderer == null || source != nextSource) {
                    renderer?.finish(false)
                    source = nextSource
                    renderer =
                        OpenCodeTranscript(
                                messages,
                                IntentFlow.spec(state.commands[source]),
                                expandedTranscriptBlocks,
                                { previewArchiveImage(it) },
                                false,
                                toolLinks(source),
                                fileLinks(source),
                                snapshot?.optJSONArray("_model_accesses"),
                                state.details.mcps,
                            )
                            .execution(state.commands[source])
                }
                val activeRenderer = requireNotNull(renderer)
                if (row.question != null) {
                    renderQuestions(activeRenderer, listOf(row.question))
                    continue
                }
                val m = requireNotNull(row.native)
                val messageId = m.value.optString("id")
                activeRenderer.append(
                    m.value,
                    messageId,
                    row.sourceQuestions,
                    page.prompts[messageId],
                )
                receipts[messageId]?.let {
                    activeRenderer.finish(false)
                    factory(
                        "intent-receipt/${it.optString("request_id")}",
                        intentHistoryInputStatus(it),
                        true,
                    )
                }
                continue
            }
            renderer?.finish(false)
            val block = requireNotNull(row.fact)
            if (block.command != null) {
                val c = block.command
                messages.defer(
                    block.key,
                    labels.getValue(c.getString("id")) to c.optLong("created_unix_ms"),
                ) {
                    IntentHistorySectionView(
                            this,
                            labels.getValue(c.getString("id")),
                            IntentHistoryProjection.time(c.optLong("created_unix_ms")),
                        )
                        .apply { tag = block.key }
                }
            } else if (block.order == 1) {
                factory(
                    block.key,
                    listOf(
                            intentHistoryEventMessage(block.entry!!, state.commands),
                            block.entry.optString("log", ""),
                        )
                        .filter(String::isNotBlank)
                        .joinToString("\n"),
                    level = block.entry.optString("level"),
                    target =
                        TranscriptReviewNavigation.command(block.entry)?.let(reviewTargets::get),
                )
            } else if (block.order == 3) {
                factory(block.key, requireNotNull(block.entry).toString(2))
            } else {
                val input = requireNotNull(block.entry)
                val renderer = OpenCodeTranscript(messages)
                renderer.submittedPrompt(
                    input.optString("prompt"),
                    FactoryStyle.BLUE,
                    IntentHistoryProjection.inputContent(input),
                    key = IntentHistoryProjection.inputMessageId(input.optString("request_id")),
                )
                renderer.finish()
                factory(
                    "intent-receipt/${input.optString("request_id")}",
                    intentHistoryInputStatus(input),
                    true,
                )
            }
        }
        renderer?.finish()
        val provisional = linkedMapOf<String, Pair<JSONObject, Boolean>>()
        for ((message, sent) in owner.sentSessionPrompts) {
            if (sent.command in state.commands && message !in nativeIds) {
                sent.body?.let { provisional[message] = it to false }
            }
        }
        for (pending in Outbox.entries(vault.get("pending"))) {
            if (
                !IntentHistoryProjection.promptTarget(
                    pending.optString("path"),
                    ticket?.optString("id").orEmpty(),
                    state.commands.values,
                )
            )
                continue
            val body = pending.optJSONObject("body") ?: continue
            provisional[IntentHistoryProjection.inputMessageId(body.optString("request_id"))] =
                body to true
        }
        for ((message, submitted) in provisional) {
            val (body, transferring) = submitted
            if (
                state.inputs.values.none {
                    it.optString("request_id") == body.optString("request_id")
                } && message !in nativeIds
            ) {
                val renderer = OpenCodeTranscript(messages)
                renderer.submittedPrompt(
                    body.optString("prompt"),
                    FactoryStyle.MUTED,
                    SubmittedPromptContent.create(
                            IntentFlow.records(body.optJSONArray("images")),
                            IntentFlow.records(body.optJSONArray("files")).map {
                                it.optString("name")
                            },
                            null,
                            null,
                        )
                        .copy(transferring = transferring),
                    key = message,
                )
                renderer.finish()
            }
        }
        scroll.publish(messages)
        if (anchor != null) {
            scroll.restore(
                anchor,
                { liveConversation === this@renderUnifiedHistory },
                { state.restoring = false },
            )
        } else {
            scroll.post { state.restoring = false }
        }
        scroll.setOnScrollChangeListener(null as View.OnScrollChangeListener?)
    }
}
