package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import org.json.JSONObject
import java.util.function.BooleanSupplier
import java.util.function.Consumer

internal class IntentHistoryState {
    val reader = ConversationHistory.Reader(true, true)
    val commands = linkedMapOf<String, JSONObject>()
    val inputs = sortedMapOf<Long, JSONObject>()
    val events = sortedMapOf<Long, JSONObject>()
    val inputPages = IntentHistoryCursors()
    val eventPages = IntentHistoryCursors()
    var details = IntentHistoryDetails()
    var nextSection = 0L
    var nextInput = 0L
    var nextEvent = 0L
    var older = false
    var jump: String? = null
    var page: ConversationHistory.Page? = null
    var restoring = false
    val loadedSources = mutableSetOf<String>()
    var detailsLoaded = false
    var inputsLoaded = false
    var eventsLoaded = false
    var contextLoaded = false
}

internal fun ActivityConversation.updateUnifiedHistory(flow: IntentFlow, current: JSONObject?, intent: JSONObject?) {
    val execution = IntentHistoryProjection.currentCommand(unifiedHistory?.commands.orEmpty(), current)
    run = execution
    selected = execution?.optString("id")
    ticket = intent
    if (intent == null) return
    with(owner) {
        bindIntentTitle(screenHeading!!, intent, true)
        bindIntentAcceptButton(titleAccept!!, flow, intent)
        titleStatus?.showIntent(flow.conversationStatus(execution, intent), intent)
        val phase = IntentFlow.state(intent)
        val model = intentModel(IntentFlow.child(IntentFlow.spec(execution), "profile"), "provider_id")
        val runner = IntentFlow.field(flow.runner(execution), "name")
        val details = listOf(model, runner).filter { it.isNotEmpty() }.joinToString(" · ")
        val pending = vault.get("pending")
        val sending = pending != null && editor?.key == sessionDraftKey(pending.optString("base"), pending.optString("draft_path")) ||
            submittedAnswers.isNotEmpty()
        val native = unifiedHistory?.page?.messages().orEmpty()
        val ended = !sending && IntentFlow.phase(execution) != "finalizing" &&
            ConversationHistory.currentTurnEnded(native, IntentFlow.field(execution, "id"))
        val outcome = ConversationHistory.currentTurnOutcome(native, IntentFlow.field(execution, "id"))
        val failed = ended && outcome in listOf("failed", "error")
        val paused = ended && outcome == "interrupted"
        val active = online && !ended && OpenCodeWorkingDots.isWorking(flow, execution, true, pending, submittedAnswers.keys, sending)
        val label = if (ended) getString(if (failed) R.string.phase_failed else if (paused) R.string.phase_paused else R.string.phase_finished)
            else flow.conversationStatus(execution, intent)
        val color = if (ended) if (failed) FactoryStyle.RED else if (paused) FactoryStyle.AMBER else FactoryStyle.GREEN else flow.conversationColor(execution, intent)
        activityRow.show(ConversationActivityState(label,
            color, details, true, true, active,
            if (execution == null) phase else null, intent.optLong("state_changed_unix_ms")))
        transcript.visibility = View.VISIBLE
        updateUnifiedComposer()
    }
}

internal fun ActivityConversation.updateUnifiedComposer() {
    if (navigation.selected != null) { updateSubsessionComposer(); return }
    val state = unifiedHistory ?: return
    val intent = ticket ?: return
    with(owner) {
        val id = intent.optString("id")
        val phase = IntentFlow.state(intent)
        val mode = IntentHistoryPolicy.mode(phase)
        val current = IntentHistoryProjection.currentCommand(state.commands, state.commands[intent.optString("execution_command")] ?: run)
        val path = when (mode) {
            IntentHistoryPolicy.Mode.REWORK -> "/v1/tasks/$id/implementation-prompt"
            IntentHistoryPolicy.Mode.DISCUSSION -> if (phase.lifecycle == "done") "/v1/tasks/$id/discussion-prompt" else current?.takeIf {
                IntentFlow.discussion(it) && it.optString("kind") == "run_agent"
            }?.let {
                if (intentFlow().nativePromptQueue(it)) "/v1/commands/${IntentFlow.root(it)}/queued-prompt"
                else "/v1/commands/${IntentFlow.root(it)}/manual-prompt"
            } ?: "/v1/tasks/$id/inputs"
            else -> "/v1/tasks/$id/inputs"
        }
        val flow = intentFlow()
        val openQuestions = IntentHistoryProjection.replyQuestions(state.commands.keys, resolvedQuestions(flow))
            .filter { navigation.mainSession.isBlank() || navigation.acceptsQuestion(it) }
            .toMutableList()
        val blocked = if (!online) "Keine Verbindung zur Factory."
        else if (openQuestions.isNotEmpty()) "Antwort benötigt" else when (mode) {
            IntentHistoryPolicy.Mode.LOCKED -> "Senden ist während Review und Integration gesperrt."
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
        updateInlineQuestions((openQuestions.filter { OpenCodeQuestion.from(it) == null } + clarifications)
            .distinctBy { it.optString("id") })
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
        if (inFlight) { forceNext = forceNext || force; return }
        inFlight = true
        forceNext = false
        snapshotNext = false
        val id = intent.optString("id")
        val knownCommands = intentFlow().runs(intent).associateBy { it.optString("id") }
        val oldCommands = IntentHistoryProjection.mergeCommands(knownCommands, state.commands.values.toList())
        val firstArchive = state.page == null && !state.older && state.jump == null
        val firstContext = !state.contextLoaded
        val oldDetails = state.details
        val older = state.older
        val jump = state.jump
        val sectionBefore = if (older && state.page?.hasOlder() != true) state.nextSection else 0L
        val inputBefore = if (older) state.nextInput else 0L
        val eventBefore = if (older) state.nextEvent else 0L
        reads.submit(Runnable {
            try {
                val client = api()
                // Native history does not depend on integration timelines,
                // settings or full prompt payloads. Use already-known identities.
                val seedSources = oldCommands.values.filter {
                    it.optString("kind") == "run_agent" && it.optString("state") != "pending"
                }.sortedWith(compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") }))
                    .map { it.optString("id") }
                val seedPage = if (firstArchive && seedSources.isNotEmpty())
                    state.reader.read(client, seedSources, force, intent.optString("execution_command")) else null
                if (seedPage != null) {
                    val loaded = state.reader.loadedSources()
                    ui(Runnable { publishUnifiedArchive(oldCommands, seedPage, loaded) })
                }
                val suffix = if (sectionBefore > 0) "?before=$sectionBefore" else ""
                val context = client.request("GET", "/v1/desktop/intents/$id/context$suffix", null)
                val commands = IntentHistoryProjection.mergeCommands(oldCommands, IntentFlow.records(context.optJSONArray("commands"))).toMutableMap()
                val ordered = commands.values.sortedWith(compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") }))
                val sources = ordered.filter { it.optString("kind") == "run_agent" && it.optString("state") != "pending" }
                    .map { it.optString("id") }
                if (jump != null && commands[jump]?.optString("kind") != "run_agent") {
                    val detail = client.request("GET", "/v1/commands/$jump/execution-context", null).optJSONObject("command")
                    if (detail != null) commands[jump] = detail
                }
                var page = if (seedPage != null && seedSources == sources) seedPage
                    else if (jump != null && jump in sources) state.reader.openAt(client, sources, jump)
                    else state.reader.read(client, sources, force, context.getJSONObject("intent").optString("execution_command"))
                if (older && page.hasOlder()) page = state.reader.older(client)
                val loadedSources = state.reader.loadedSources()
                val archivePage = page
                if (archivePage !== seedPage) ui(Runnable { publishUnifiedArchive(commands, archivePage, loadedSources) })
                val details = oldDetails.refresh(context.getJSONObject("intent").optLong("revision"), force,
                    { client.request("GET", "/v1/tasks/$id", null) },
                    { client.optionalObject("/v1/tasks/$id/settings") },
                    { client.array("/v1/mcp/local/choices") })
                val inputs = client.request("GET", "/v1/tasks/$id/inputs" + if (inputBefore > 0) "?before=$inputBefore" else "", null)
                val events = client.request("GET", "/v1/tasks/$id/history" + if (eventBefore > 0) "?before=$eventBefore" else "", null)
                val fullQuestions = questionDetails.read(client, IntentFlow.records(context.optJSONArray("questions")),
                    commands.keys, null, true)
                val navigationRoot = IntentFlow.root(commands[context.getJSONObject("intent").optString("execution_command")])
                val family = if (navigationRoot.isNotBlank()) client.optionalObject("/v1/commands/$navigationRoot/subagents") else null
                ui(Runnable {
                    if (liveConversation !== this@requestUnifiedHistory || !foreground) { inFlight = false; return@Runnable }
                    val anchor = if (scroll.following() || jump != null) null else TranscriptAnchors.capture(messages, scroll)
                    state.commands.clear(); state.commands.putAll(commands)
                    state.details = details
                    state.detailsLoaded = true
                    state.inputsLoaded = true
                    state.eventsLoaded = true
                    state.page = page
                    state.loadedSources.addAll(loadedSources)
                    if (older || firstContext) state.nextSection = context.optLong("next_before")
                    state.contextLoaded = true
                    state.inputPages.observe(inputBefore, inputs.optLong("next_before"),
                        IntentFlow.records(inputs.optJSONArray("entries")).map { it.optLong("sequence") })
                    state.eventPages.observe(eventBefore, events.optLong("next_before"),
                        IntentFlow.records(events.optJSONArray("entries")).map { it.optLong("sequence") })
                    state.nextInput = state.inputPages.next()
                    state.nextEvent = state.eventPages.next()
                    IntentFlow.records(inputs.optJSONArray("entries")).forEach { state.inputs[it.optLong("sequence")] = it }
                    IntentFlow.records(events.optJSONArray("entries")).forEach { state.events[it.optLong("sequence")] = it }
                    state.older = false
                    val fresh = context.getJSONObject("intent")
                    setSnapshot(IntentHistoryProjection.applyContext(snapshot, context,
                        intentFlow().find("tickets", id)))
                    loadedView?.observeIntent(fresh)
                    ticket = if ((ticket?.optLong("revision") ?: 0L) > fresh.optLong("revision")) ticket else fresh
                    val shownTicket = requireNotNull(ticket)
                    run = commands[shownTicket.optString("execution_command")]
                    // Question details are read through the established identity API.
                    displayedQuestions = fullQuestions
                    if (family != null) showSubagents(navigationRoot, family)
                    intentReadError = ""
                    renderUnifiedHistory(anchor)
                    updateUnifiedHistory(intentFlow(), run, shownTicket)
                    historyReady = true
                    viewport.showLoading(false)
                    hasOlder = page.hasOlder() || state.nextSection > 0 || state.nextInput > 0 || state.nextEvent > 0
                    finish()
                })
            } catch (failure: Exception) {
                ui(Runnable {
                    if (liveConversation !== this@requestUnifiedHistory || !foreground) { inFlight = false; return@Runnable }
                    intentReadError = failure.message ?: "Intent-Verlauf konnte nicht geladen werden."
                    viewport.showLoading(false)
                    toast(intentReadError)
                    intentIntegrationLabel(messages, intentReadError, FactoryStyle.RED)
                    val retry = ConversationActionView(this)
                    retry.show("Erneut versuchen", if (online) null else "Keine Verbindung zur Factory.",
                        Runnable { requestUnifiedHistory(true) })
                    messages.addView(retry)
                    finish()
                })
            }
        })
    }
}

private fun ActivityConversation.publishUnifiedArchive(
    commands: Map<String, JSONObject>, page: ConversationHistory.Page, loaded: Set<String>
) {
    val state = unifiedHistory ?: return
    with(owner) {
        if (liveConversation !== this@publishUnifiedArchive || !foreground) return
        val anchor = if (scroll.following()) null else TranscriptAnchors.capture(messages, scroll)
        state.commands.putAll(commands)
        state.page = page
        state.loadedSources.addAll(loaded)
        historyReady = true
        viewport.showLoading(false)
        renderUnifiedHistory(anchor)
        updateUnifiedHistory(intentFlow(), run, ticket)
    }
}

internal fun ActivityConversation.renderUnifiedHistory(anchor: TranscriptAnchors.Anchor?) {
    if (renderSubsession()) return
    val state = unifiedHistory ?: return
    val page = state.page ?: return
    with(owner) {
        state.restoring = true
        messages.removeAllViews()
        for (loaded in listOf(state.detailsLoaded, state.inputsLoaded, state.eventsLoaded)) {
            if (!loaded) messages.addView(ContentSkeleton(this, ContentSkeleton.Kind.HISTORY),
                LinearLayout.LayoutParams(-1, dp(112)))
        }
        ticket?.let { renderIntentSupport(messages, it) }
        for (error in state.details.errors.values) intentIntegrationLabel(messages, error, FactoryStyle.RED)
        if (state.details.errors.isNotEmpty()) {
            val retry = ConversationActionView(this)
            retry.show("Erneut versuchen", if (online) null else "Keine Verbindung zur Factory.", Runnable { requestUnifiedHistory(true) })
            messages.addView(retry)
        }
        val owned = IntentHistoryProjection.ownedMessages(state.commands, page.messages())
        toolOutput?.refresh(owned)
        fun factory(key: String, text: String, receipt: Boolean = false,
            level: String = "") {
            val color = when (level) {
                "error" -> FactoryStyle.RED
                "warning" -> FactoryStyle.AMBER
                "user_action" -> FactoryStyle.PURPLE
                else -> if (receipt) FactoryStyle.MUTED else FactoryStyle.PETROL
            }
            val panel = IntentHistoryActivityView(this, text, receipt, color)
            panel.tag = key
            messages.addView(panel, LinearLayout.LayoutParams(-1, -2))
        }
        val commands = state.commands.values.sortedWith(compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") }))
        val visible = owned.map { it.source() }.toSet()
        state.details.payload?.let { payload ->
            val header = TranscriptPanelView.plain(this, getString(R.string.intent_history_order), FactoryStyle.MUTED, true)
            header.tag = "intent-order"
            messages.addView(header)
            val renderer = OpenCodeTranscript(messages)
            renderer.submittedPrompt(MainActivity.intentPrompt(payload), FactoryStyle.BLUE,
                SubmittedPromptContent.create(IntentFlow.records(payload.optJSONArray("images")),
                    IntentFlow.records(payload.optJSONArray("files")).map { it.optString("name") }, null, null), key = "intent-order-body")
            renderer.finish()
        }
        ticket?.let { renderIntentSettings(messages, it, state.details.settings, state.details.settingsUnavailable, state.details.mcps) }
        val nativeIds = page.messages().map { it.value().optString("id") }.toSet()
        val blocks = mutableListOf<IntentHistoryProjection.Fact>()
        commands.forEachIndexed { n, c ->
            if (c.optString("id") in state.loadedSources || c.optString("id") in visible || c.optString("state") == "pending" || c.optString("kind") != "run_agent") blocks += IntentHistoryProjection.Fact(
                c.optLong("created_unix_ms"), 0, n.toLong(), "intent-section/${c.optString("id")}", command = c)
            if (c.optString("kind") != "run_agent" && !c.isNull("result")) {
                val at = IntentHistoryProjection.completionTime(state.events.values, c)
                    ?: commands.getOrNull(n + 1)?.optLong("created_unix_ms") ?: Long.MAX_VALUE
                blocks += IntentHistoryProjection.Fact(at, 3, n.toLong(), "intent-result/${c.optString("id")}",
                    entry = c.getJSONObject("result"), source = c.optString("id"))
            }
        }
        val oldest = blocks.filter { it.command != null }.minOfOrNull { it.time } ?: Long.MAX_VALUE
        val newest = blocks.filter { it.command != null }.maxOfOrNull { it.time } ?: 0L
        commands.filter { it.optString("kind") == "run_agent" && it.optString("id") !in state.loadedSources &&
            it.optString("state") != "pending" && it.optLong("created_unix_ms") in oldest..newest }.forEach {
            blocks += IntentHistoryProjection.Fact(it.optLong("created_unix_ms"), 0, 0, "intent-section/${it.optString("id")}", command = it, gap = true)
        }
        val eventStart = if (commands.isEmpty() || (!page.hasOlder() && state.nextSection == 0L)) 0L else oldest
        state.events.values.filter { it.optLong("created_unix_ms") >= eventStart }.forEach {
            blocks += IntentHistoryProjection.Fact(it.optLong("created_unix_ms"), 1, it.optLong("sequence"), "intent-event/${it.optLong("sequence")}", entry = it,
                source = it.optString("command_id").takeIf(String::isNotEmpty))
        }
        state.inputs.values.filter { "msg_factory_queue_" + it.optString("request_id").replace("-", "") !in nativeIds }.forEach {
            blocks += IntentHistoryProjection.Fact(if (it.isNull("delivered_unix_ms")) it.optLong("accepted_unix_ms") else it.optLong("delivered_unix_ms"),
                2, it.optLong("sequence"), "intent-input/${it.optString("request_id")}", entry = it,
                source = it.optString("command_id").takeIf(String::isNotEmpty))
        }
        val counts = mutableMapOf<String, Int>()
        val questions = displayedQuestions.orEmpty().mapNotNull { OpenCodeQuestion.from(it) }
        val placements = questions.map { it to it.placement(owned) }
        val before = placements.filter { it.second.before() }.groupBy({ it.second.index() }, { it.first })
        val after = placements.filter { !it.second.before() }.groupBy({ it.second.index() }, { it.first })
        val indices = owned.withIndex().associate { it.value.value().optString("id") to it.index }
        var renderer: OpenCodeTranscript? = null
        var source: String? = null
        for (row in IntentHistoryProjection.merge(owned, blocks)) {
            val m = row.native
            if (m != null) {
                if (renderer == null || source != m.source()) {
                    renderer?.finish(false)
                    source = m.source()
                    renderer = OpenCodeTranscript(messages, IntentFlow.spec(state.commands[source]), expandedTranscriptBlocks,
                        Consumer { previewArchiveImage(it) }, false, toolLinks(source), fileLinks(source))
                        .execution(state.commands[source])
                }
                val activeRenderer = requireNotNull(renderer)
                val n = indices.getValue(m.value().optString("id"))
                renderQuestions(activeRenderer, before[n])
                activeRenderer.append(m.value(), m.value().optString("id"), after[n].orEmpty(), page.prompts()[m.value().optString("id")])
                renderQuestions(activeRenderer, after[n])
                state.inputs.values.find { "msg_factory_queue_" + it.optString("request_id").replace("-", "") == m.value().optString("id") }?.let {
                    activeRenderer.finish(false)
                    factory("intent-receipt/${it.optString("request_id")}", intentHistoryInputStatus(it), true)
                }
                continue
            }
            renderer?.finish(false)
            val block = requireNotNull(row.fact)
            if (block.command != null) {
                val c = block.command
                val role = intentHistoryPhase(c)
                val n = (counts[role] ?: 0) + 1; counts[role] = n
                factory(block.key, "$role · $n · ${IntentFlow.runRole(c)} · ${c.optString("state")}")
                if (block.gap) {
                    val open = android.widget.Button(this).apply {
                        setText(R.string.intent_section_open)
                        setOnClickListener { state.jump = c.optString("id"); requestUnifiedHistory(false) }
                    }
                    messages.addView(open)
                    continue
                }
            } else if (block.order == 1) {
                factory(block.key, listOf(block.entry!!.optString("message"), block.entry.optString("log", ""))
                    .filter(String::isNotBlank).joinToString("\n"), level = block.entry.optString("level"))
            } else if (block.order == 3) {
                factory(block.key, requireNotNull(block.entry).toString(2))
            } else {
                val input = requireNotNull(block.entry)
                val renderer = OpenCodeTranscript(messages)
                renderer.submittedPrompt(input.optString("prompt"), FactoryStyle.BLUE,
                    IntentHistoryProjection.inputContent(input),
                    key = IntentHistoryProjection.inputMessageId(input.optString("request_id")))
                renderer.finish()
                factory("intent-receipt/${input.optString("request_id")}", intentHistoryInputStatus(input), true)
            }
        }
        renderer?.let { renderQuestions(it, after[-1]); it.finish() }
        val pending = vault.get("pending")
        if (pending?.optString("path") == "/v1/tasks/${ticket?.optString("id")}/inputs") {
            val body = pending.optJSONObject("body")
            if (body != null && state.inputs.values.none { it.optString("request_id") == body.optString("request_id") } &&
                IntentHistoryProjection.inputMessageId(body.optString("request_id")) !in nativeIds) {
                val renderer = OpenCodeTranscript(messages)
                renderer.submittedPrompt(body.optString("prompt"), FactoryStyle.MUTED,
                    SubmittedPromptContent.create(IntentFlow.records(body.optJSONArray("images")),
                        IntentFlow.records(body.optJSONArray("files")).map { it.optString("name") }, null, null),
                    key = IntentHistoryProjection.inputMessageId(body.optString("request_id")))
                renderer.finish()
            }
        }
        if (state.jump != null) {
            val key = "intent-section/${state.jump}"
            scroll.pauseFollowing()
            TranscriptAnchors.restore(messages, scroll, TranscriptAnchors.Anchor(key, 0),
                BooleanSupplier { liveConversation === this@renderUnifiedHistory }, Consumer { state.restoring = false })
            state.jump = null
        } else if (anchor != null) {
            TranscriptAnchors.restore(messages, scroll, anchor, BooleanSupplier { liveConversation === this@renderUnifiedHistory },
                Consumer { state.restoring = false })
        } else {
            if (scroll.following()) scroll.jumpToEnd()
            scroll.post { state.restoring = false }
        }
        scroll.setOnScrollChangeListener { _, _, y, _, oldY ->
            if (!state.restoring && y < oldY && y < dp(48) && !inFlight && hasOlder) {
                state.older = true
                requestUnifiedHistory(false)
            }
        }
    }
}
