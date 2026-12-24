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
    var navigation: View? = null
    var restoring = false
    val loadedSources = mutableSetOf<String>()
}

internal fun ActivityConversation.updateUnifiedHistory(flow: IntentFlow, current: JSONObject?, intent: JSONObject?) {
    run = current
    selected = current?.optString("id")
    ticket = intent
    if (intent == null) return
    with(owner) {
        bindIntentTitle(screenHeading!!, intent, true)
        bindIntentAcceptButton(titleAccept!!, flow, intent)
        titleStatus?.showIntent(flow.conversationStatus(current, intent), intent)
        val phase = IntentFlow.state(intent)
        activityRow.show(ConversationActivityState(phase.label(true), flow.conversationColor(current, intent), "",
            true, true, phase.pillStatus == "working", phase, intent.optLong("state_changed_unix_ms")))
        transcript.visibility = View.VISIBLE
        updateUnifiedComposer()
    }
}

internal fun ActivityConversation.updateUnifiedComposer() {
    val state = unifiedHistory ?: return
    val intent = ticket ?: return
    with(owner) {
        val id = intent.optString("id")
        val phase = IntentFlow.state(intent)
        val mode = IntentHistoryPolicy.mode(phase)
        val current = state.commands[intent.optString("execution_command")] ?: run
        val path = when (mode) {
            IntentHistoryPolicy.Mode.REWORK -> "/v1/tasks/$id/implementation-prompt"
            IntentHistoryPolicy.Mode.DISCUSSION -> if (phase.lifecycle == "done") "/v1/tasks/$id/discussion-prompt" else current?.takeIf {
                IntentFlow.discussion(it) && it.optString("kind") == "run_agent"
            }?.let {
                if (IntentFlow(snapshot).nativePromptQueue(it)) "/v1/commands/${IntentFlow.root(it)}/queued-prompt"
                else "/v1/commands/${IntentFlow.root(it)}/manual-prompt"
            } ?: "/v1/tasks/$id/inputs"
            else -> "/v1/tasks/$id/inputs"
        }
        val blocked = if (!online) "Keine Verbindung zur Factory." else when (mode) {
            IntentHistoryPolicy.Mode.LOCKED -> "Senden ist während Review und Integration gesperrt."
            IntentHistoryPolicy.Mode.ANSWER -> "Antwort benötigt"
            else -> sessionWriteBlocker()
        }
        // The draft key belongs to the Intent, not the current native session.
        updateEditor("/v1/tasks/$id/inputs", path, blocked)
        editor?.let {
            it.intentSession = true
            it.intentImplementation = mode == IntentHistoryPolicy.Mode.INTERJECT
            it.intentLabel = mode.label
            it.intentMode = mode
            it.intentInput = path.endsWith("/inputs")
            it.action(mode.label, blocked, false)
        }
        val questions = IntentFlow(snapshot).intentClarifications(intent)
        // Native question identities remain the normal reply controller's input.
        if (mode == IntentHistoryPolicy.Mode.ANSWER || reply != null) {
            updateQuestionTool(IntentFlow(snapshot), displayedQuestions.orEmpty().filter {
                MainActivity.questionOpen(it) || IntentFlow.answerQueued(it)
            }.toMutableList())
        } else if (questions.isNotEmpty()) {
            for (question in questions) inlineQuestion(question, replyControls)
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
        val oldCommands = state.commands.toMap()
        val oldDetails = state.details
        val older = state.older
        val jump = state.jump
        val sectionBefore = if (older && state.page?.hasOlder() != true) state.nextSection else 0L
        val inputBefore = if (older) state.nextInput else 0L
        val eventBefore = if (older) state.nextEvent else 0L
        reads.submit(Runnable {
            try {
                val client = api()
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
                var page = if (jump != null && jump in sources) state.reader.openAt(client, sources, jump)
                    else state.reader.read(client, sources, force, context.getJSONObject("intent").optString("execution_command"))
                if (older && page.hasOlder()) page = state.reader.older(client)
                val loadedSources = state.reader.loadedSources()
                val details = oldDetails.refresh(context.getJSONObject("intent").optLong("revision"), force,
                    { client.request("GET", "/v1/tasks/$id", null) },
                    { client.optionalObject("/v1/tasks/$id/settings") },
                    { client.array("/v1/mcp/local/choices") })
                val inputs = client.request("GET", "/v1/tasks/$id/inputs" + if (inputBefore > 0) "?before=$inputBefore" else "", null)
                val events = client.request("GET", "/v1/tasks/$id/history" + if (eventBefore > 0) "?before=$eventBefore" else "", null)
                val fullQuestions = questionDetails.read(client, IntentFlow.records(context.optJSONArray("questions")),
                    commands.keys, null, true)
                ui(Runnable {
                    if (liveConversation !== this@requestUnifiedHistory || !foreground) { inFlight = false; return@Runnable }
                    val anchor = if (scroll.following() || jump != null) null else TranscriptAnchors.capture(messages, scroll)
                    state.commands.clear(); state.commands.putAll(commands)
                    state.details = details
                    state.page = page
                    state.loadedSources.addAll(loadedSources)
                    if (older || oldCommands.isEmpty()) state.nextSection = context.optLong("next_before")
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
                    setSnapshot(IntentHistoryProjection.applyContext(snapshot, context))
                    ticket = if ((ticket?.optLong("revision") ?: 0L) > fresh.optLong("revision")) ticket else fresh
                    val shownTicket = requireNotNull(ticket)
                    run = commands[shownTicket.optString("execution_command")]
                    // Question details are read through the established identity API.
                    displayedQuestions = fullQuestions
                    intentReadError = ""
                    renderUnifiedHistory(anchor)
                    updateUnifiedHistory(IntentFlow(snapshot), run, shownTicket)
                    historyReady = true
                    hasOlder = page.hasOlder() || state.nextSection > 0 || state.nextInput > 0 || state.nextEvent > 0
                    finish()
                })
            } catch (failure: Exception) {
                ui(Runnable {
                    intentReadError = failure.message ?: "Intent-Verlauf konnte nicht geladen werden."
                    toast(intentReadError)
                    finish()
                })
            }
        })
    }
}

internal fun ActivityConversation.renderUnifiedHistory(anchor: TranscriptAnchors.Anchor?) {
    val state = unifiedHistory ?: return
    val page = state.page ?: return
    with(owner) {
        state.restoring = true
        messages.removeAllViews()
        ticket?.let { renderIntentSupport(messages, it) }
        for (error in state.details.errors.values) intentIntegrationLabel(messages, error, FactoryStyle.RED)
        if (state.details.errors.isNotEmpty()) {
            val retry = ConversationActionView(this)
            retry.show("Erneut versuchen", if (online) null else "Keine Verbindung zur Factory.", Runnable { requestUnifiedHistory(true) })
            messages.addView(retry)
        }
        val owned = IntentHistoryProjection.ownedMessages(state.commands, page.messages())
        state.navigation?.let { info?.removeView(it) }
        val nav = android.widget.Button(this).apply {
            text = "Zu Abschnitt springen"
            setOnClickListener {
                val ordered = state.commands.values.sortedBy { it.optLong("created_unix_ms") }
                android.app.AlertDialog.Builder(this@with).setTitle("Zu Abschnitt springen")
                    .setItems((listOf("Aktueller Schritt") + ordered.mapIndexed { n, c ->
                        "${IntentHistoryProjection.phase(c)} · ${n + 1} · ${IntentHistoryProjection.time(c.optLong("created_unix_ms"))}"
                    } + if (state.nextSection > 0) listOf("Ältere Abschnitte") else emptyList()).toTypedArray()) { _, which ->
                        if (which == ordered.size + 1) state.older = true
                        else state.jump = (if (which == 0) ordered.lastOrNull() else ordered[which - 1])?.optString("id")
                        requestUnifiedHistory(false)
                    }.show()
            }
        }
        state.navigation = nav
        info?.addView(nav)
        fun factory(key: String, text: String) {
            val panel = TranscriptPanelView.plain(this, text, FactoryStyle.TEXT, true)
            FactoryStyle.markFactoryOrder(panel)
            panel.tag = key
            messages.addView(panel, LinearLayout.LayoutParams(-1, -2))
        }
        val commands = state.commands.values.sortedWith(compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") }))
        val visible = owned.map { it.source() }.toSet()
        state.details.payload?.let { payload ->
            val header = TranscriptPanelView.plain(this, "Auftrag · ${IntentHistoryProjection.time(payload.optLong("created_unix_ms"))}", FactoryStyle.MUTED, true)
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
        data class Block(val time: Long, val order: Int, val key: String, val command: JSONObject? = null,
                         val entry: JSONObject? = null, val native: List<ConversationHistory.Message>? = null, val gap: Boolean = false)
        val blocks = mutableListOf<Block>()
        commands.forEachIndexed { n, c ->
            if (c.optString("id") in state.loadedSources || c.optString("id") in visible || c.optString("state") == "pending" || c.optString("kind") != "run_agent") blocks += Block(
                c.optLong("created_unix_ms"), 0, "intent-section/${c.optString("id")}", command = c,
                native = owned.filter { it.source() == c.optString("id") })
        }
        val oldest = blocks.minOfOrNull { it.time } ?: Long.MAX_VALUE
        val newest = blocks.maxOfOrNull { it.time } ?: 0L
        commands.filter { it.optString("kind") == "run_agent" && it.optString("id") !in state.loadedSources &&
            it.optString("state") != "pending" && it.optLong("created_unix_ms") in oldest..newest }.forEach {
            blocks += Block(it.optLong("created_unix_ms"), 0, "intent-section/${it.optString("id")}", command = it, gap = true)
        }
        val eventStart = if (commands.isEmpty() || (!page.hasOlder() && state.nextSection == 0L)) 0L else oldest
        state.events.values.filter { it.optLong("created_unix_ms") >= eventStart }.forEach {
            blocks += Block(it.optLong("created_unix_ms"), 1, "intent-event/${it.optLong("sequence")}", entry = it)
        }
        state.inputs.values.filter { "msg_factory_queue_" + it.optString("request_id").replace("-", "") !in nativeIds }.forEach {
            blocks += Block(it.optLong("accepted_unix_ms"), 2, "intent-input/${it.optString("request_id")}", entry = it)
        }
        blocks.sortWith(compareBy({ it.time }, { it.order }, { it.key }))
        val counts = mutableMapOf<String, Int>()
        for (block in blocks) {
            if (block.command != null) {
                val c = block.command
                val role = IntentHistoryProjection.phase(c)
                val n = (counts[role] ?: 0) + 1; counts[role] = n
                factory(block.key, "$role · $n · ${IntentFlow.runRole(c)} · ${IntentHistoryProjection.time(c.optLong("created_unix_ms"))} · ${c.optString("state")}")
                if (block.gap) {
                    val open = android.widget.Button(this).apply {
                        text = "Abschnitt öffnen"
                        setOnClickListener { state.jump = c.optString("id"); requestUnifiedHistory(false) }
                    }
                    messages.addView(open)
                    continue
                }
                val renderer = OpenCodeTranscript(messages)
                for (m in block.native.orEmpty()) {
                    renderer.append(m.value(), m.value().optString("id"), emptyList(), page.prompts()[m.value().optString("id")])
                    state.inputs.values.find { "msg_factory_queue_" + it.optString("request_id").replace("-", "") == m.value().optString("id") }?.let {
                        renderer.finish()
                        factory("intent-receipt/${it.optString("request_id")}", "${IntentHistoryProjection.time(it.optLong("accepted_unix_ms"))} · ${IntentHistoryPolicy.inputStatus(it)}")
                    }
                }
                renderer.finish()
                if (c.optString("kind") != "run_agent" && !c.isNull("result")) {
                    factory("intent-result/${c.optString("id")}", c.getJSONObject("result").toString(2))
                }
            } else if (block.order == 1) {
                factory(block.key, "Factory · ${IntentHistoryProjection.time(block.time)}\n${block.entry!!.optString("message")}\n${block.entry.optString("log", "")}")
            } else {
                val input = requireNotNull(block.entry)
                val renderer = OpenCodeTranscript(messages)
                val attachments = input.optJSONArray("attachments")?.let { values ->
                    (0 until values.length()).map(values::optString)
                }.orEmpty()
                renderer.submittedPrompt(input.optString("prompt"), FactoryStyle.BLUE,
                    SubmittedPromptContent.create(emptyList(), attachments, null, null), key = block.key)
                renderer.finish()
                factory(block.key, "${IntentHistoryProjection.time(block.time)} · ${IntentHistoryPolicy.inputStatus(input)}")
            }
        }
        val pending = vault.get("pending")
        if (pending?.optString("path") == "/v1/tasks/${ticket?.optString("id")}/inputs") {
            val body = pending.optJSONObject("body")
            if (body != null && state.inputs.values.none { it.optString("request_id") == body.optString("request_id") }) {
                val renderer = OpenCodeTranscript(messages)
                renderer.submittedPrompt(body.optString("prompt"), FactoryStyle.MUTED, key = "intent-pending/${body.optString("request_id")}")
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
