package dev.yoloforge.mobile

import android.graphics.Color
import android.view.KeyEvent
import android.view.ViewGroup
import android.widget.LinearLayout
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.MainActivity.Companion.MANUAL_PROMPT
import dev.yoloforge.mobile.MainActivity.SessionControls
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal fun MainActivity.session(
    latest: JSONObject?,
    back: (() -> Unit)? = { this.showSection() },
) {
    session(latest, null, back)
}

internal fun MainActivity.session(
    latest: JSONObject?,
    ticket: JSONObject?,
    back: (() -> Unit)?,
    implementationRevision: Long = -1,
    integrator: Boolean =
        ticket != null && latest != null && RunPhase.of(latest) == RunPhase.MERGER,
    pane: IntentPane = IntentPane.SESSION,
) {
    if (ticket == null && latest != null && intentFlow().supports("intent-history-input-v1")) {
        val linked = intentFlow().sessionIntent(IntentFlow.root(latest))
        if (linked != null) {
            session(latest, linked, back, implementationRevision, false, IntentPane.SESSION)
            return
        }
    }
    val selectedTicket = if (ticket == null) null else ticket.optString("id")
    val selectedRun = if (latest == null) null else latest.optString("id")
    if (
        ticket == null &&
            selectedRun != null &&
            !selectedContext(
                null,
                IntentFlow.root(latest),
                "OpenCode",
                back,
                {
                    session(
                        find("commands", selectedRun),
                        if (selectedTicket == null) null else find("tickets", selectedTicket),
                        back,
                        implementationRevision,
                    )
                },
            )
    )
        return
    if (ticket != null)
        try {
            viewQuery =
                intentSessionQuery(
                    selectedTicket,
                    if (latest == null) null else IntentFlow.root(latest),
                )
            viewKey = ""
        } catch (failure: JSONException) {
            throw IllegalStateException(failure)
        }
    val project =
        if (ticket == null) commandProject(latest)
        else find("projects", ticket.optString("project_id"))
    conversationScreen("OpenCode", back, project)
    val id = IntentFlow.field(latest, "id")
    openRun = if (latest == null) null else id
    openTicket = if (ticket == null) null else ticket.optString("id")
    val flow = intentFlow()
    val header = surface.getChildAt(0) as LinearLayout
    val info = conversationControls()
    val transcript = conversationTranscript()
    info.setPadding(dp(14), dp(14), dp(14), dp(8))
    info.setBackgroundColor(FactoryStyle.PANEL)
    val routing = ticket != null && latest != null && RunPhase.of(latest) == RunPhase.ORCHESTRATOR
    val live: ActivityConversation =
        ActivityConversation(
            this@session,
            if (routing) "" else id,
            null,
            back,
            transcript,
            followsRun(flow, latest, ticket),
        )
    live.integrator = integrator
    if (ticket != null && flow.supports("intent-history-input-v1")) {
        live.unifiedHistory = IntentHistoryState()
        live.integrator = false
    }
    live.intentPane = pane
    live.titleStatus = PhaseStatusState()
    live.implementationRevision = implementationRevision
    live.loadingIntentContext = ticket != null && latest == null && !integrator
    if (live.unifiedHistory == null) {
        live.phaseStrip = PhaseSelectorView(this, requireNotNull(live.titleStatus))
        surface.addView(
            live.phaseStrip,
            surface.indexOfChild(pageBody),
            LinearLayout.LayoutParams(-1, -2),
        )
    }
    live.info = info
    liveConversation = live
    live.bindState()
    bindSessionMenu(header, live)
    live.update(flow, latest, ticket, null)
    if (ticket != null && latest != null) {
        live.request(false, true)
        if (live.unifiedHistory == null) live.snapshotNext = true
    } else live.requestSnapshot()
}

internal fun MainActivity.column(): LinearLayout {
    val view = LinearLayout(this)
    view.setOrientation(LinearLayout.VERTICAL)
    return view
}

internal fun MainActivity.conversationControls(): LinearLayout {
    val controls = column()
    controls.setPadding(dp(14), 0, dp(14), 0)
    page.addView(controls)
    return controls
}

internal fun MainActivity.conversationTranscript(): LinearLayout {
    val width = surface.getLayoutParams()
    width.width = ViewGroup.LayoutParams.MATCH_PARENT
    surface.setLayoutParams(width)
    page.setPadding(0, 0, 0, 0)
    page.setBackgroundColor(Color.BLACK)
    val transcript = transcript()
    page.addView(transcript, LinearLayout.LayoutParams(-1, -2))
    return transcript
}

internal fun MainActivity.transcript(): LinearLayout {
    val transcript = column()
    transcript.setBackgroundColor(Color.BLACK)
    val horizontal = dp(TranscriptInsets.Horizontal)
    transcript.setPadding(
        horizontal,
        dp(TranscriptInsets.Top),
        horizontal,
        dp(TranscriptInsets.Bottom),
    )
    return transcript
}

internal fun MainActivity.discussionPromptBlocker(flow: IntentFlow): String? {
    return completedPromptBlocker(flow, "intent-discussion-prompt-v1")
}

internal fun MainActivity.completedPromptBlocker(flow: IntentFlow, capability: String?): String? {
    return completedPromptBlocker(flow, capability, online, intentStateIncompatible)
}

internal fun completedPromptBlocker(
    flow: IntentFlow,
    capability: String?,
    online: Boolean,
    intentStateIncompatible: Boolean,
): String? {
    if (intentStateIncompatible) return IncompatibleServer().message
    if (!online) return "Keine Verbindung zur Factory."
    return if (flow.supports(capability)) null
    else "Die Factory-Version unterstützt diese Aktion noch nicht."
}

internal fun MainActivity.sessionControls(
    flow: IntentFlow,
    shown: JSONObject?,
    ticket: JSONObject?,
): SessionControls =
    sessionControls(flow, shown, ticket, online, intentStateIncompatible, ::sessionClosed)

internal fun sessionControls(
    flow: IntentFlow,
    shown: JSONObject?,
    ticket: JSONObject?,
    online: Boolean,
    intentStateIncompatible: Boolean,
    sessionClosed: (JSONObject) -> Boolean,
): SessionControls {
    var ticket = ticket
    val root = IntentFlow.root(shown)
    if (ticket == null) ticket = flow.sessionIntent(root)
    if (
        ticket != null &&
            IntentFlow.state(ticket) == IntentState.DiscussionClosed &&
            IntentFlow.permits(ticket, "reopen") &&
            flow.supports("intent-discussion-prompt-v1") &&
            (shown == null || IntentFlow.discussion(shown))
    )
        return MainActivity.SessionControls(
            discussionPromptPath(ticket),
            completedPromptBlocker(
                flow,
                "intent-discussion-prompt-v1",
                online,
                intentStateIncompatible,
            ),
            null,
            null,
            false,
            false,
            null,
        )
    if (
        flow.supports("intent-implementation-prompt-v1") &&
            IntentFlow.canRestartImplementation(ticket, shown)
    )
        return MainActivity.SessionControls(
            implementationPromptPath(ticket),
            completedPromptBlocker(
                flow,
                "intent-implementation-prompt-v1",
                online,
                intentStateIncompatible,
            ),
            null,
            null,
            false,
            false,
            null,
        )
    if (finishedIntent(ticket) || IntentFlow.blocksImplementationPrompt(ticket))
        return MainActivity.SessionControls(null, null, null, null, false, false, null)
    val latest = flow.latestRun(root)
    if (
        latest == null ||
            (IntentFlow.field(shown, "id") != IntentFlow.field(latest, "id")) ||
            sessionClosed(latest)
    )
        return MainActivity.SessionControls(null, null, null, null, false, false, null)
    if (ticket == null || root != IntentFlow.root(flow.command(ticket)))
        ticket = flow.sessionIntent(root)
    val manual = flow.manual(root)
    val chat = flow.supports("session-chat-v1")
    val deferred = flow.deferredManualTurn(root)
    val waiting = "pending" == IntentFlow.field(deferred, "state")
    val discussionOpen =
        manual && flow.supports("intent-discussion-v1") && IntentFlow.discussionIntent(ticket)
    val canTakeOver = !manual && flow.canTakeOver(ticket, latest)
    val queued = deferred == null && flow.nativePromptQueue(latest)
    val offline =
        if (intentStateIncompatible) IncompatibleServer().message
        else if (online) null else "Keine Verbindung zur Factory."
    val questionBlocked = flow.promptQuestionBlocker(latest)
    val blocked =
        if (offline != null) offline
        else if (questionBlocked != null) questionBlocked
        else if (
            ticket != null &&
                (IntentFlow.field(latest, "id") != IntentFlow.field(ticket, "execution_command") ||
                    !IntentFlow.permits(ticket, "prompt") && !IntentFlow.permits(ticket, "manual"))
        )
            "Der aktuelle Intent-Lauf erlaubt hier keinen Prompt."
        else if (waiting) "Warte, bis der vorherige Prompt an OpenCode übergeben wurde."
        else if (deferred != null)
            "Diese Session kann nicht fortgesetzt werden. Starte den Intent über „Jetzt implementieren“ neu."
        else if (discussionOpen && !queued && IntentFlow.live(latest))
            "In dieser Session läuft noch ein Auftrag."
        else null
    val discussionBlocked =
        if (offline != null) offline
        else if (!IntentFlow.permits(ticket, "implement"))
            "Der Intent-Zustand erlaubt derzeit keine Entscheidung."
        else if (questionBlocked != null) questionBlocked
        else if ("succeeded" != IntentFlow.field(latest, "state"))
            "Warte, bis ein OpenCode-Prompt erfolgreich abgeschlossen ist."
        else null
    val handoffBlocked =
        if (offline != null) offline
        else if (ticket != null && !IntentFlow.permits(ticket, "handoff"))
            "Der Intent-Zustand erlaubt derzeit keine Übergabe."
        else if (waiting || !flow.idle(root)) "In dieser Session läuft noch ein Auftrag."
        else if (!IntentFlow.hasReviewSnapshot(latest))
            "Der Runner hat noch keinen abgeschlossenen Review-Snapshot gespeichert."
        else null
    return MainActivity.SessionControls(
        if (manual || canTakeOver && chat)
            (if (queued) queuedPromptPath(root) else "/v1/commands/" + root + MANUAL_PROMPT)
        else null,
        blocked,
        if (discussionOpen) ticket else null,
        discussionBlocked,
        ticket == null && canTakeOver && !chat && flow.supports("manual-session-v1"),
        ticket == null &&
            !discussionOpen &&
            (manual ||
                canTakeOver &&
                    IntentFlow.field(latest, "state") == "succeeded" &&
                    IntentFlow.permits(ticket, "handoff")),
        handoffBlocked,
    )
}

internal fun MainActivity.bindSessionMenu(header: LinearLayout, live: ActivityConversation) {
    val scope = live.directId ?: IntentFlow.field(live.ticket, "id")
    if (scope.isNotEmpty() && live.ticket == null)
        statisticsButton(header, if (live.directId == null) "intent" else "chat", scope)
    val actions = iconButton(header, R.drawable.ic_dots_three, "OpenCode-Aktionen", null)
    OverflowMenu.bind(actions) { menu ->
        if (live.ticket != null) {
            if (scope.isNotEmpty()) statisticsMenu(menu, "intent", scope)
            if (live.unifiedHistory != null)
                menu.action(getString(R.string.intent_jump_section)) { live.chooseIntentSection() }
        }
        val optionsBlocked =
            if (!online) "Keine Verbindung zur Factory."
            else if (
                live.initialOptions != null &&
                    live.direct != null &&
                    live.direct!!.isNull("selection")
            )
                null
            else if (!intentFlow().supports("session-options-v1")) "Factory aktualisieren."
            else if (
                live.run == null ||
                    live.showingOrchestrator() ||
                    live.intentPane == IntentPane.INTENT ||
                    live.direct != null && "archived" == live.direct!!.optString("state")
            )
                "Für diese Ansicht können keine Session-Einstellungen gespeichert werden."
            else null
        val queuedModel =
            live.ticket?.takeIf {
                intentFlow().supports(IntentModels.CAPABILITY) && IntentModels.editable(it)
            }
        menu.action(
            "Modell ändern",
            0,
            if (queuedModel == null) optionsBlocked
            else if (!online) "Keine Verbindung zur Factory." else pendingIntentWriteBlocker(),
        ) {
            if (queuedModel != null) openIntentModel(queuedModel)
            else openSessionOptions(live, true)
        }
        val intentMcps = live.ticket
        val mcpBlocked =
            if (intentMcps == null) optionsBlocked
            else if (!online) "Keine Verbindung zur Factory."
            else if (!intentFlow().supports(IntentMcps.CAPABILITY)) "Factory aktualisieren."
            else pendingIntentWriteBlocker()
        menu.action("MCPs ändern", 0, mcpBlocked) {
            if (intentMcps != null) openIntentMcps(intentMcps) else openSessionOptions(live, false)
        }
        menu.action("Aktualisieren") { live.request(true) }
        live.ticket?.let { intentDependencyMenu(menu, intentFlow(), it) }
        val editor = live.editor
        if (editor != null && editor.canAttach()) {
            menu.action("Anhang auswählen") { pickSessionAttachment(editor) }
            if (!editor.images.isEmpty() || !editor.files.isEmpty())
                menu.action("Anhänge entfernen") {
                    editor.images.clear()
                    editor.files.clear()
                    editor.update()
                    editor.persist()
                }
        }
        if (live.ticket != null && !finishedIntent(live.ticket))
            menu.action("Intent-Verlauf und Aktionen") { intentDetails(live.ticket) }
        if (live.directId == null && live.run != null)
            menu.action("Archiv und Anhänge") {
                val run = live.run
                val ticket = live.ticket
                archive(run!!.optString("id"), 0, null, { session(run, ticket, live.back) })
            }
        if (
            live.controls != null &&
                live.controls!!.discussion != null &&
                IntentFlow.permits(live.controls!!.discussion, "close") &&
                IntentFlow.permits(live.controls!!.discussion, "implement")
        ) {
            menu.action("Ohne Umsetzung abschließen", 0, live.controls!!.discussionBlocked) {
                discussion(live.controls!!.discussion, "close")
            }
            menu.action("Umsetzung einreihen", 0, live.controls!!.discussionBlocked) {
                discussion(live.controls!!.discussion, "implement")
            }
        }
        if (live.controls?.handoff == true) {
            menu.action(
                "An Factory übergeben",
                0,
                sessionWriteBlocker() ?: live.controls!!.handoffBlocked,
            ) {
                setManual(IntentFlow.root(live.run), false)
            }
        }
        if (live.ticket != null)
            intentActionMenu(menu, intentFlow(), live.ticket!!, true, includeModel = false)
        if (manualDirectActions(live.direct)) {
            val brief = live.followUpBrief()
            if (brief != null)
                menu.action(
                    "Folge-Intent erstellen …",
                    0,
                    if (!online) "Keine Verbindung zur Factory." else null,
                ) {
                    openDirectFollowUp(live.direct!!, brief.first, brief.second)
                }
            menu.action("Release vorbereiten", 0, directReleaseBlocked()) {
                directRelease(live.direct!!)
            }
        }
        if (live.direct != null && "archived" == live.direct!!.optString("state")) {
            val direct = live.direct
            if (direct?.optBoolean("release_agent") == false) {
                val blocked =
                    when {
                        !online -> "Keine Verbindung zur Factory."
                        !intentFlow().supports(UNARCHIVE_CAPABILITY) -> "Factory aktualisieren."
                        else -> pendingIntentWriteBlocker()
                    }
                menu.action("Aus Archiv holen", 0, blocked) {
                    write(
                        "/v1/directs/${direct.getString("id")}/archive",
                        newRequest().put("archived", false),
                    )
                }
            }
            val merger = find("commands", IntentFlow.field(direct, "current_command_id"))
            if ("merger" == IntentFlow.field(IntentFlow.spec(merger), "role"))
                menu.action("Integrator-Verlauf") {
                    archive(merger!!.optString("id"), 0, null, { directSession(direct!!) })
                }
            menu.action("Verknüpften Intent öffnen") {
                readRelease(
                    "/v1/directs/" + direct!!.optString("id") + "/result-intent",
                    readRelease@{ reply ->
                        if (reply.isNull("ticket_id")) {
                            toast("Kein Intent aus diesem Chat erstellt.")
                            return@readRelease
                        }
                        readRelease(
                            "/v1/tasks/" + reply.optString("ticket_id"),
                            { ticket -> this.intentDetails(ticket) },
                        )
                    },
                )
            }
        }
    }
}

internal fun MainActivity.openSessionOptions(live: ActivityConversation, model: Boolean) {
    if (live.initialOptions != null && live.direct != null && live.direct!!.isNull("selection")) {
        showSessionOptions(
            live,
            model,
            requireNotNull(live.initialOptions),
            null,
            null,
            { liveConversation == live },
        )
        return
    }
    val root =
        if (live.direct != null) IntentFlow.field(live.direct, "root_command_id")
        else IntentFlow.root(live.run)
    if (root.isEmpty()) {
        toast("Die OpenCode-Session wurde noch nicht gestartet.")
        return
    }
    val project =
        (if (live.direct != null) live.direct!!.optString("project_id")
        else if (live.ticket != null) live.ticket!!.optString("project_id") else projectId)!!
    loadSessionOptions(live, model, project, root, { liveConversation == live })
}

internal fun MainActivity.showSessionOptions(
    live: ActivityConversation?,
    model: Boolean,
    options: DirectOptions,
    path: String?,
    current: JSONObject?,
    stillActive: () -> Boolean,
    intentRevision: Long? = null,
    mcpProject: String? = null,
) {
    val initial = current == null
    val note =
        if (initial || intentRevision != null) null else "Gilt ab dem nächsten OpenCode-Turn."
    if (model) {
        val models: MutableList<DirectOptions.Model> =
            ArrayList<DirectOptions.Model>(options.models)
        var active = if (initial) live!!.initialModel else -1
        if (!initial) {
            models.removeAt(0)
            val selected = current.optJSONObject("model")
            active = -1
            for (i in models.indices) if (
                IntentFlow.field(models.get(i).value, "access_id") ==
                    IntentFlow.field(selected, "access_id") &&
                    IntentFlow.field(models.get(i).value, "model_id") ==
                        IntentFlow.field(selected, "model_id")
            )
                active = i
            if (active < 0) {
                models.add(0, DirectOptions.Model(intentModel(selected, "access_id"), selected))
                active = 0
            }
        }
        ModelOptionsDialog(
                this,
                "Modell ändern",
                options,
                models,
                active,
                if (initial) live!!.initialReasoning
                else current.optJSONObject("reasoning") ?: ReasoningOptions.inherit(),
                note,
                accept@{ chosen, reasoning ->
                    if (!stillActive() || initial && !live!!.direct!!.isNull("selection"))
                        return@accept
                    try {
                        if (initial) {
                            live!!.initialModel = chosen
                            live.initialReasoning = reasoning
                            live.initialOptionsView!!.selectModel(chosen)
                            live.refreshInitialReasoning()
                        } else {
                            val request = newRequest()
                            val body: JSONObject =
                                if (intentRevision != null)
                                    IntentModels.selectionRequest(
                                        request.getString("request_id"),
                                        intentRevision,
                                        requireNotNull(models.get(chosen).value),
                                        reasoning,
                                    )
                                else
                                    request.put(
                                        "change",
                                        JSONObject()
                                            .put(
                                                "selection",
                                                JSONObject()
                                                    .put("model", models.get(chosen).value)
                                                    .put("reasoning", reasoning),
                                            ),
                                    )
                            write("PUT", requireNotNull(path), body)
                        }
                    } catch (e: Exception) {
                        toast("Session-Einstellungen konnten nicht gespeichert werden.")
                    }
                },
            )
            .show()
        return
    }
    val selected: MutableSet<String> = LinkedHashSet<String>()
    if (initial) selected.addAll(live!!.initialMcps)
    else {
        val ids = current.optJSONArray("optional_mcps")
        if (ids != null) for (i in 0..<ids.length()) selected.add(ids.optString(i))
    }
    val picker =
        McpPickerDialog(
            this,
            "MCPs ändern",
            options.mcps,
            selected,
            note,
            choose@{ chosen ->
                if (!stillActive() || initial && !live!!.direct!!.isNull("selection")) return@choose
                try {
                    if (initial) {
                        live!!.initialMcps.clear()
                        live.initialMcps.addAll(chosen)
                    } else {
                        val body: JSONObject =
                            if (intentRevision != null)
                                JSONObject(
                                    IntentMcps.selectionRequest(
                                            newRequest().getString("request_id"),
                                            intentRevision,
                                            chosen,
                                        )
                                        .toString()
                                )
                            else
                                newRequest()
                                    .put(
                                        "change",
                                        JSONObject().put("optional_mcps", JSONArray(chosen)),
                                    )
                        write("PUT", requireNotNull(path), body)
                    }
                } catch (e: Exception) {
                    toast("Session-Einstellungen konnten nicht gespeichert werden.")
                }
            },
        )
    picker.show()
    val project =
        (mcpProject
            ?: if (live?.direct != null) live.direct!!.optString("project_id")
            else if (live?.ticket != null) live.ticket!!.optString("project_id") else projectId)!!
    watchMcps(
        project,
        { picker.isShowing() && stillActive() },
        { fresh ->
            options.mcps.clear()
            options.mcps.addAll(fresh.mcps)
            picker.replaceChoices(fresh.mcps, false)
        },
    )
}

internal fun MainActivity.handleInterruptKey(event: KeyEvent): Boolean {
    val conversation = liveConversation ?: return false
    val editor = conversation.editor
    if (editor == null || !editor.isShown() || !editor.isFocused()) {
        conversation.interruptEscape.reset()
        return false
    }
    if (event.getKeyCode() == KeyEvent.KEYCODE_ESCAPE && event.hasNoModifiers()) {
        if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0)
            conversation.interruptKey()
        return true
    }
    return false
}
