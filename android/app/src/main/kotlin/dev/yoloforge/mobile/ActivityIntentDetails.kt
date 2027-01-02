package dev.yoloforge.mobile

import android.util.Log
import android.widget.LinearLayout
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.ModelLabels.label
import java.util.UUID
import org.json.JSONObject

internal fun MainActivity.intentDetails(ticket: JSONObject?, retry: Boolean = false) {
    if (ticket == null) {
        showSection()
        return
    }
    if (finishedIntent(ticket)) {
        session(intentFlow().currentRun(ticket), ticket, back = { this.showSection() })
        return
    }
    val selected = ticket.optString("id")
    val draft = IntentFlow.state(ticket) == IntentState.Draft
    val complete = !draft && intentFlow().supports("intent-history-input-v1")
    if (
        !complete &&
            online &&
            !selectedContext(selected, null, { intentDetails(find("tickets", selected)) })
    )
        return
    val current =
        find("tickets", selected)?.takeIf { it.optLong("revision") >= ticket.optLong("revision") }
            ?: ticket
    val cached =
        if (!complete || retry) null
        else
            liveConversation?.let { conversation ->
                conversation.unifiedHistory?.let {
                    CompleteIntentDetails.cached(current, it, conversation.historyReady)
                }
            }
    val header =
        intentScreen(
            "Intent",
            { this.showSection() },
            find("projects", current.optString("project_id")),
        )
    if (!complete) {
        renderIntentDetails(header, ticket, legacy = true)
        return
    }
    if (cached != null) {
        showCompleteIntentDetails(header, current, cached)
        return
    }
    if (!online && !retry) {
        renderIntentDetails(header, current, error = "Keine Verbindung zur Factory.")
        return
    }
    contentLoading("Der Intent-Verlauf wird gerade geladen.")
    val started = generation
    navigationRead {
        val result =
            try {
                val client = api()
                Result.success(
                    CompleteIntentDetails.read(selected) { client.request("GET", it, null) }
                )
            } catch (cancelled: InterruptedException) {
                throw cancelled
            } catch (failure: Exception) {
                Result.failure(failure)
            }
        ui {
            if (generation != started) return@ui
            result.fold(
                { showCompleteIntentDetails(header, current, it) },
                {
                    val reason = (it as? Exception)?.let(::factoryFailureMessage).orEmpty()
                    Log.w("YoloForge", "Intent-Verlauf konnte nicht geladen werden. $reason")
                    renderIntentDetails(
                        header,
                        current,
                        error = "Verlauf konnte nicht geladen werden. $reason".trimEnd(),
                    )
                },
            )
            loading(false)
        }
    }
}

private fun MainActivity.showCompleteIntentDetails(
    header: LinearLayout,
    ticket: JSONObject,
    document: CompleteIntentDetails,
) {
    val id = ticket.optString("id")
    val current = find("tickets", id) ?: ticket
    document.context?.let { context ->
        setSnapshot(IntentHistoryProjection.applyContext(snapshot, context, current))
        loadedView?.observeIntent(context.getJSONObject("intent"))
    }
    val payload = document.payload
    val fresh =
        if (payload.optLong("revision") < current.optLong("revision")) current
        else {
            loadedView?.fullIntent = payload
            payload
        }
    renderIntentDetails(header, fresh, document)
}

private fun MainActivity.renderIntentDetails(
    header: LinearLayout,
    ticket: JSONObject,
    document: CompleteIntentDetails? = null,
    legacy: Boolean = false,
    error: String? = null,
) {
    val flow = intentFlow()
    val command = flow.command(ticket)
    val run = flow.currentRun(ticket)
    bindIntentTitle(screenHeading, ticket, true)
    openTicket = ticket.optString("id")
    intentDetailActions(header, flow, ticket, command, run)
    val presentation = flow.presentation(ticket)
    val status = presentation.label
    val explanation = flow.statusDescription(ticket)
    val runner = infrastructureObservations.connections.intent(flow, ticket)
    collectionContent(labels = listOf(status)) {
        ActionHelp(explanation, null) {
            ComposeStatusPill(
                status,
                intentWaitColor(presentation.state, presentation.since, presentation.color),
                offline = runner.offline(),
            )
        }
    }
    collectionContent(labels = listOf(explanation)) { IntentLiteralScreen(explanation) }
    if (
        IntentFlow.state(ticket)
            .allowsRunnerReassignment(
                !IntentFlow.field(ticket, "execution_command").isEmpty(),
                !IntentFlow.field(ticket, "requested_session").isEmpty(),
            ) && flow.editable(ticket)
    ) {
        collectionAction(page, "Runner wechseln") { beginDraftEdit(ticket, true) }
    }
    sectionLabel(page, "Prompt")
    val original = IntentText.prompt(document?.payload ?: ticket)
    val prompt = IntentPromptContent.from(original)
    collectionContent(
        labels =
            prompt.blocks?.let(TranscriptRichTextProjection::textBlocks)
                ?: listOf(
                    if (TextPolicy.trim(original).isEmpty()) "Kein Prompt hinterlegt." else original
                )
    ) {
        IntentPromptScreen(prompt)
    }
    val assigned =
        if (command == null) find("commands", ticket.optString("requested_session", ""))
        else command
    val spec = if (assigned == null) null else assigned.optJSONObject("agent_spec")
    val model =
        intentModel(if (spec == null) null else spec.optJSONObject("profile"), "provider_id")
    collectionContent {
        val reads by intentDetailsModel.state.collectAsStateWithLifecycle()
        val selection =
            (if (document == null) reads.model else document.model?.takeIf { command == null })
                ?.let { intentModel(it, "access_id") }
                .orEmpty()
        IntentMetadataScreen(
            if (selection.isEmpty()) "Modell: " + model.ifEmpty { "Default" }
            else getString(R.string.model_selection, selection)
        )
        if (reads.modelFailed)
            IntentLiteralScreen("Modellauswahl konnte nicht geladen werden.", FactoryStyle.RED)
    }
    val runnerLabel =
        intentRunnerLabel(
            if (assigned == null) IntentFlow.field(ticket, "requested_runner")
            else IntentFlow.field(assigned, "runner_id")
        )
    collectionContent(labels = listOf("Runner: $runnerLabel")) {
        IntentMetadataScreen(runner.assignment(runnerLabel))
    }

    for (question in flow.intentClarifications(ticket)) inlineQuestion(question, page)
    val recovery =
        IntentRecovery.resolve(flow, ticket, online, { problem -> flow.problemOpen(problem) })
    if (recovery != null) renderIntentRecovery(page, recovery, ticket)
    if (IntentFlow.state(ticket) != IntentState.Draft) {
        collectionAction(page, "Orchestrator") {
            openOrchestrator(ticket, { intentDetails(ticket) })
        }
        if (flow.hasIntegration(ticket))
            collectionAction(page, "Integrator") {
                openIntentIntegration(ticket, { intentDetails(ticket) })
            }
        sectionLabel(page, "Verlauf")
        val complete = document?.let { IntentDetailHistory().after(it.history) }
        collectionContent {
            val reads by intentDetailsModel.state.collectAsStateWithLifecycle()
            val history =
                complete ?: if (legacy) reads.history else IntentDetailHistory(error = error)
            val linked = HashSet<String>()
            if (run != null) linked.add(run.optString("id"))
            val rows =
                history.entries.map { entry ->
                    val label =
                        when (entry.factoryOrder) {
                            "prompt" -> getString(R.string.factory_order_prompt)
                            "deterministic" -> getString(R.string.factory_order_deterministic)
                            else -> null
                        }
                    val command = find("commands", entry.command)
                    val open: (() -> Unit)? =
                        if (isAgentRun(command) && linked.add(command!!.optString("id"))) {
                            { session(command, ticket, back = { intentDetails(ticket) }) }
                        } else null
                    IntentHistoryRow(entry, label, open)
                }
            IntentHistoryScreen(history, rows, intentDetailsModel::loadHistory)
            if (!legacy && document == null)
                CollectionAction("Erneut versuchen") { intentDetails(ticket, retry = true) }
        }
    }
    if (!legacy) return
    val id = ticket.optString("id")
    val repository =
        try {
            val client = api()
            IntentDetailsRepository(
                { before ->
                    client.request(
                        "GET",
                        "/v1/tasks/$id/history" + if (before == 0L) "" else "?before=$before",
                        null,
                    )
                },
                { client.optionalObject("/v1/tasks/$id/models") },
            )
        } catch (failure: Exception) {
            IntentDetailsRepository({ throw failure }, { throw failure })
        }
    intentDetailsModel.open(
        repository,
        history = IntentFlow.state(ticket) != IntentState.Draft,
        autoHistory = online && IntentFlow.state(ticket) != IntentState.Draft,
        model = online && command == null,
    )
}

internal fun MainActivity.intentDetailActions(
    header: LinearLayout,
    flow: IntentFlow,
    ticket: JSONObject,
    command: JSONObject?,
    run: JSONObject?,
) {
    val actions: MutableMap<String, () -> Unit> = LinkedHashMap<String, () -> Unit>()
    val draft = IntentFlow.state(ticket) == IntentState.Draft
    if (draft) {
        if (online && flow.editable(ticket)) {
            actions.put("Entwurf bearbeiten", { beginDraftEdit(ticket) })
        }
    } else if (online) {
        if (flow.editable(ticket)) {
            actions.put("Bearbeiten", { beginDraftEdit(ticket) })
            actions.put("Aus der Queue nehmen", { beginDraftEdit(ticket, false) })
        }
        if (IntentFlow.retryable(ticket, command))
            actions.put("Erneut ausführen", { retryIntent(ticket, command!!) })
        if (flow.supports("cancel-intent-v1") && IntentFlow.permits(ticket, "cancel"))
            actions.put("Intent abbrechen", { showIntentStateConfirmation(ticket, false) })
    }
    if (run != null || IntentFlow.permits(ticket, "reopen"))
        actions.put("OpenCode anzeigen", { session(run, ticket, back = { intentDetails(ticket) }) })
    val more = iconButton(header, R.drawable.ic_dots_three, "Weitere Intent-Aktionen", null)
    OverflowMenu.bind(more) { menu ->
        intentDependencyMenu(menu, flow, ticket)
        statisticsMenu(menu, "intent", IntentFlow.field(ticket, "id"))
        actions.forEach { (title: String, run: () -> Unit) -> menu.action(title, run) }
        if (draft) {
            if (draftDeleteAvailable(flow, ticket))
                menu.action(
                    "Intent löschen",
                    R.drawable.ic_trash,
                    if (online) null else "Keine Verbindung zur Factory.",
                ) {
                    deleteDraft(flow, ticket)
                }
        } else intentActionMenu(menu, flow, ticket, true)
    }
}

internal fun MainActivity.draftDeleteAvailable(flow: IntentFlow, ticket: JSONObject?): Boolean {
    return flow.supports("delete-intent-v2") ||
        flow.supports("delete-inactive-intent-v1") &&
            IntentFlow.field(ticket, "execution_command").isEmpty()
}

internal fun MainActivity.deleteDraft(flow: IntentFlow, ticket: JSONObject) {
    val id = ticket.optString("id")
    val guarded =
        flow.supports("delete-inactive-intent-v1") &&
            IntentFlow.field(ticket, "execution_command").isEmpty()
    val path = "/v1/tasks/$id/" + if (guarded) "inactive" else "intent"
    val blocked =
        when {
            !online -> "Keine Verbindung zur Factory."
            guarded && Outbox.canEnqueue(vault.get("pending"), api().base, "DELETE", path) -> null
            else -> pendingIntentWriteBlocker()
        }
    if (blocked != null) {
        toast(blocked)
        return
    }
    compactConfirmation(
        "Intent löschen",
        "Diesen Entwurf endgültig löschen?",
        "Löschen",
        compactConfirmation@{
            if (!online) {
                toast("Keine Verbindung zur Factory.")
                return@compactConfirmation
            }
            val current = find("tickets", id)
            if (
                (!guarded && current == null) ||
                    (current != null && IntentFlow.state(current) != IntentState.Draft)
            ) {
                toast("Diese Aktion ist im aktuellen Intent-Zustand nicht verfügbar.")
                return@compactConfirmation
            }
            try {
                val body: JSONObject = newRequest()
                if (guarded)
                    body
                        .put("expected_revision", ticket.getLong("revision"))
                        .put("execution_command", JSONObject.NULL)
                write("DELETE", path, body, IntentDraftState.editKey(api().base, id))
            } catch (failure: Exception) {
                toast("Entwurf konnte nicht gelöscht werden.")
            }
        },
    )
}

internal fun MainActivity.intentActionMenu(
    menu: OverflowMenu,
    flow: IntentFlow,
    ticket: JSONObject,
    includeAccept: Boolean,
    includeModel: Boolean = true,
) {
    if (includeModel && flow.supports(IntentMcps.CAPABILITY))
        menu.action(
            "MCPs ändern",
            0,
            if (!online) "Keine Verbindung zur Factory." else pendingIntentWriteBlocker(),
        ) {
            openIntentMcps(ticket)
        }
    if (includeModel && flow.supports(IntentModels.CAPABILITY) && IntentModels.editable(ticket))
        menu.action(
            "Modell ändern",
            0,
            if (!online) "Keine Verbindung zur Factory." else pendingIntentWriteBlocker(),
        ) {
            openIntentModel(ticket)
        }
    menu.action("Intent löschen", R.drawable.ic_trash, intentDeleteBlocker(flow, ticket)) {
        compactConfirmation(
            "Intent löschen",
            "Der Intent wird entfernt. OpenCode-Verlauf und Dateien bleiben erhalten.",
            "Löschen",
            compactConfirmation@{
                val blocked = intentDeleteBlocker(intentFlow(), ticket)
                if (blocked != null) {
                    toast(blocked)
                    return@compactConfirmation
                }
                intentAction("DELETE", "/v1/tasks/" + ticket.optString("id") + "/intent", null)
            },
        )
    }
    if (offlineRestartAvailable(ticket))
        menu.action("Auf anderem Runner neu starten …") { confirmOfflineRestart(ticket) }
    for (action in IntentAction.entries) {
        if (action == IntentAction.Archive || action == IntentAction.Unarchive) {
            if (
                action.permittedBy(IntentFlow.state(ticket)) &&
                    (action == IntentAction.Archive) == ticket.optBoolean("keep_active")
            ) {
                menu.action(action.label, 0, intentActionBlocker(flow, ticket, action)) {
                    sendIntentAction(ticket, action)
                }
            }
            continue
        }
        if (action == IntentAction.Accept) {
            if (includeAccept && IntentFlow.permits(ticket, "accept"))
                menu.action(
                    action.label,
                    R.drawable.ic_check,
                    intentActionBlocker(flow, ticket, action),
                ) {
                    sendIntentAction(ticket, action)
                }
            continue
        }
        if (
            action == IntentAction.Implement &&
                IntentFlow.discussionIntent(ticket) &&
                flow.supports("intent-discussion-v1")
        )
            continue
        menu.action(action.label + " …", 0, intentActionBlocker(flow, ticket, action)) {
            compactConfirmation(
                action.label,
                action.help,
                action.label,
                { sendIntentAction(ticket, action) },
            )
        }
    }
}

internal fun MainActivity.intentDeleteBlocker(flow: IntentFlow, ticket: JSONObject?): String? {
    if (intentStateIncompatible) return IncompatibleServer().message
    return flow.deleteBlocker(ticket, online, pendingIntentWriteBlocker())
}

internal fun MainActivity.intentActionBlocker(
    flow: IntentFlow,
    ticket: JSONObject?,
    action: IntentAction?,
): String? {
    val blocked =
        if (intentStateIncompatible) IncompatibleServer().message
        else if (!online) "Keine Verbindung zur Factory."
        else if (!flow.supports("intent-actions-v1"))
            "Die Factory-Version unterstützt diese Aktion noch nicht."
        else pendingIntentWriteBlocker()
    return if (blocked == null) flow.actionBlocker(ticket, action!!) else blocked
}

internal fun MainActivity.sendIntentAction(ticket: JSONObject, action: IntentAction) {
    if (
        intentActionBlocker(intentFlow(), ticket, action) != null ||
            !compatibleIntentSnapshot(false)
    )
        return
    val key = overviewCloseKey(ticket.optString("id"))
    try {
        val body: JSONObject =
            newRequest()
                .put("expected_revision", ticket.getLong("revision"))
                .put("action", action.code)
        if (action == IntentAction.Accept) {
            overviewDismissals.begin(key)
            animateOverviewUpdate()
        }
        write("POST", "/v1/tasks/" + ticket.getString("id") + "/action", body)
    } catch (failure: Exception) {
        if (action == IntentAction.Accept) {
            overviewDismissals.failed(
                key,
                failure.message ?: "Intent-Aktion konnte nicht ausgeführt werden.",
            )
            animateOverviewUpdate()
        }
        toast("Intent-Aktion konnte nicht ausgeführt werden.")
    }
}

internal fun MainActivity.pendingIntentWriteBlocker(): String? {
    try {
        return if (vault.get("pending") == null) null
        else "Der vorherige Auftrag wird gerade abgeglichen."
    } catch (failure: Exception) {
        return "Der lokale Auftragsstatus ist nicht verfügbar."
    }
}

internal fun MainActivity.retryIntent(ticket: JSONObject, command: JSONObject) {
    try {
        write(
            "/v1/tasks/" + ticket.getString("id") + "/retry",
            newRequest()
                .put("expected_revision", ticket.getLong("revision"))
                .put("previous_command", command.getString("id")),
        )
    } catch (e: Exception) {
        toast("Intent konnte nicht erneut eingereiht werden.")
    }
}

internal fun MainActivity.intentAction(method: String, path: String, data: JSONObject?) {
    try {
        write(
            method,
            path,
            if (data == null) newRequest() else data.put("request_id", UUID.randomUUID().toString()),
        )
    } catch (e: Exception) {
        toast("Intent-Aktion konnte nicht ausgeführt werden.")
    }
}

internal fun MainActivity.showIntentStateConfirmation(ticket: JSONObject, done: Boolean) {
    val title = if (done) "Als umgesetzt bestätigen" else "Intent abbrechen"
    val hint =
        if (done)
            "Bestätige nur, wenn die Änderungen bereits übernommen wurden. Der fehlgeschlagene Integrator-Lauf bleibt im Verlauf."
        else "Der Intent bleibt im Archiv. Ein laufender Auftrag wird zum Stopp aufgefordert."
    compactConfirmation(
        title,
        hint,
        if (done) "Bestätigen" else "Intent abbrechen",
        {
            try {
                intentAction(
                    "POST",
                    if (done) "/v1/tasks/${ticket.getString("id")}/action"
                    else "/v1/tickets/${ticket.getString("id")}/cancel",
                    JSONObject().put("expected_revision", ticket.getLong("revision")).apply {
                        if (done) put("action", "accept")
                    },
                )
            } catch (e: Exception) {
                toast("Intent-Status konnte nicht geändert werden.")
            }
        },
    )
}

internal fun MainActivity.discussion(ticket: JSONObject?, action: String?) {
    try {
        if (!IntentFlow.permits(ticket, action) || !online) {
            toast("Diese Aktion ist im aktuellen Intent-Zustand nicht verfügbar.")
            return
        }
        write(
            "/v1/tasks/" + ticket!!.getString("id") + "/discussion",
            newRequest().put("action", action),
        )
    } catch (e: Exception) {
        toast("Diskussion konnte nicht geändert werden.")
    }
}

internal fun MainActivity.beginDraftEdit(
    ticket: JSONObject,
    keepQueued: Boolean = IntentFlow.state(ticket) != IntentState.Draft,
) {
    try {
        if (vault.get("pending") != null) {
            deliveryNotice()
            return
        }
        val id = ticket.getString("id")
        val saved = vault.get(IntentDraftState.editKey(api().base, id))
        val previous = IntentFlow.child(saved, "ticket")
        if (previous != null && previous.optLong("revision") != ticket.optLong("revision")) {
            draftConflict(ticket, previous, saved!!)
            return
        }
        val request =
            JSONObject()
                .put("request_id", UUID.randomUUID().toString())
                .put("expected_revision", ticket.getLong("revision"))
        if (keepQueued) request.put("keep_queued", true)
        else if (saved != null && !IntentFlow.field(saved, "edit_token").isEmpty())
            request.put("edit_token", saved.getString("edit_token"))
        write("/v1/tasks/" + id + "/edit", request)
    } catch (e: Exception) {
        Log.w("YoloForge", "Draft could not be opened", e)
        toast("Entwurf konnte nicht geöffnet werden.")
    }
}

internal fun MainActivity.draftConflict(
    ticket: JSONObject,
    previous: JSONObject,
    saved: JSONObject,
) {
    val started = generation
    loading("Der Serverstand des Entwurfs wird gerade geladen.")
    background {
        val server = api().request("GET", "/v1/tasks/" + ticket.getString("id"), null)
        ui {
            if (generation != started) return@ui
            loading(false)
            screen(
                "Serverstand vergleichen",
                { intentDetails(ticket) },
                find("projects", ticket.optString("project_id")),
            )
            sectionLabel(page, "Lokaler Entwurf")
            text(saved.optString("prompt"))
            sectionLabel(page, "Serverstand")
            text(IntentText.prompt(server))
            button("Serverstand übernehmen") {
                try {
                    vault.put(IntentDraftState.editKey(api().base, previous.getString("id")), null)
                    beginDraftEdit(server)
                } catch (e: Exception) {
                    toast("Serverstand konnte nicht übernommen werden.")
                }
            }
            if (intentFlow().editable(server)) {
                button("Lokalen Entwurf weiterbearbeiten") {
                    try {
                        vault.put(
                            IntentDraftState.editKey(api().base, server.getString("id")),
                            JSONObject(saved.toString()).put("ticket", server),
                        )
                        beginDraftEdit(server)
                    } catch (e: Exception) {
                        toast("Lokaler Entwurf konnte nicht wieder geöffnet werden.")
                    }
                }
            }
        }
    }
}

internal fun MainActivity.intentModel(selection: JSONObject?, providerKey: String): String {
    return label(
        selection,
        providerKey,
        if (snapshot == null) null else snapshot!!.optJSONArray("_model_accesses"),
    )
}
