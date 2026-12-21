package dev.yoloforge.mobile

import android.content.Intent
import android.graphics.Typeface
import android.util.Log
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Companion.editDraftKey
import dev.yoloforge.mobile.MainActivity.Companion.intentPrompt
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.PromptDelivery.actions
import java.util.UUID
import java.util.function.Consumer
import java.util.function.Predicate
import org.json.JSONObject
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle

internal fun MainActivity.intentDetails(ticket: JSONObject?) {
    if (ticket == null) {
        showSection()
        return
    }
    if (finishedIntent(ticket)) {
        session(
            IntentFlow(snapshot).currentRun(ticket),
            ticket,
            Runnable { this.showSection() })
        return
    }
    val selected = ticket.optString("id")
    if (!selectedContext(
            selected,
            null,
            Runnable { intentDetails(find("tickets", selected)) })
    ) return
    val flow = IntentFlow(snapshot)
    val command = flow.command(ticket)
    val run = flow.currentRun(ticket)
    val header = intentScreen(
        "Intent",
        Runnable { this.showSection() },
        find("projects", ticket.optString("project_id"))
    )
    bindIntentTitle(screenHeading!!, ticket, true)
    openTicket = ticket.optString("id")
    intentDetailActions(header, flow, ticket, command, run)
    val status = flow.status(ticket).orEmpty()
    collectionContent(labels = listOf(status)) {
        ActionHelp(flow.statusDescription(ticket).orEmpty(), null) {
            ComposeStatusPill(status, intentWaitColor(IntentFlow.state(ticket),
                ticket.optLong("state_changed_unix_ms"), IntentFlow.intentColor(ticket)))
        }
    }
    if (IntentFlow.state(ticket).allowsRunnerReassignment(
            !IntentFlow.field(ticket, "execution_command").isEmpty(),
            !IntentFlow.field(ticket, "requested_session").isEmpty()
        ) && flow.editable(ticket)
    ) {
        collectionAction(page, "Runner wechseln", Runnable { beginDraftEdit(ticket, true) })
    }
    sectionLabel(page!!, "Prompt")
    val original: String = intentPrompt(ticket)
    val prompt = IntentPromptContent.from(original)
    collectionContent(labels = prompt.blocks?.let(TranscriptRichTextProjection::textBlocks)
        ?: listOf(if (TextPolicy.trim(original).isEmpty()) "Kein Prompt hinterlegt." else original)) {
        IntentPromptScreen(prompt)
    }
    val assigned = if (command == null) find(
        "commands",
        ticket.optString("requested_session", "")
    ) else command
    val spec = if (assigned == null) null else assigned.optJSONObject("agent_spec")
    val model =
        intentModel(if (spec == null) null else spec.optJSONObject("profile"), "provider_id")
    collectionContent {
        val reads by intentDetailsModel.state.collectAsStateWithLifecycle()
        val selection = reads.model?.let { intentModel(it, "access_id") }.orEmpty()
        IntentMetadataScreen(if (selection.isEmpty()) "Modell: " + model.ifEmpty { "Default" }
            else getString(R.string.model_selection, selection))
        if (reads.modelFailed) IntentLiteralScreen("Modellauswahl konnte nicht geladen werden.", FactoryStyle.RED)
    }
    val runnerLabel =
        "Runner: " + intentRunnerLabel(
            if (assigned == null) IntentFlow.field(
                ticket,
                "requested_runner"
            ) else IntentFlow.field(assigned, "runner_id")
        )
    collectionContent(labels = listOf(runnerLabel)) { IntentMetadataScreen(runnerLabel) }
    val routingNote = IntentFlow.visibleRoutingNote(ticket)
    if (!routingNote.isEmpty()) collectionContent(labels = listOf(routingNote)) { IntentLiteralScreen(routingNote) }
    for (question in flow.intentClarifications(ticket)) inlineQuestion(question, page!!)
    val recovery = IntentRecovery.Companion.resolve(
        flow,
        ticket,
        online,
        Predicate { problem -> flow.problemOpen(problem) })
    if (recovery != null) renderIntentRecovery(page!!, recovery, ticket)
    if (IntentFlow.state(ticket) != IntentState.Draft) {
        collectionAction(page,
            "Orchestrator",
            Runnable { openOrchestrator(ticket, Runnable { intentDetails(ticket) }) })
        if (flow.hasIntegration(ticket)) collectionAction(page,
            "Integrator",
            Runnable { openIntentIntegration(ticket, Runnable { intentDetails(ticket) }) })
        sectionLabel(page!!, "Verlauf")
        collectionContent {
            val reads by intentDetailsModel.state.collectAsStateWithLifecycle()
            val linked = HashSet<String>()
            if (run != null) linked.add(run.optString("id"))
            val rows = reads.entries.map { entry ->
                val label = when (entry.factoryOrder) {
                    "prompt" -> getString(R.string.factory_order_prompt)
                    "deterministic" -> getString(R.string.factory_order_deterministic)
                    else -> null
                }
                val command = find("commands", entry.command)
                val open: (() -> Unit)? = if (isAgentRun(command) && linked.add(command!!.optString("id")))
                    { { session(command, ticket, Runnable { intentDetails(ticket) }) } } else null
                IntentHistoryRow(entry, date(entry.time), label, open)
            }
            IntentHistoryScreen(reads, rows, intentDetailsModel::loadHistory)
        }
    }
    val id = ticket.optString("id")
    val repository = try {
        val client = api()
        IntentDetailsRepository({ before ->
            client.request("GET", "/v1/tasks/$id/history" + if (before == 0L) "" else "?before=$before", null)
        }, { client.optionalObject("/v1/tasks/$id/models") })
    } catch (failure: Exception) { IntentDetailsRepository({ throw failure }, { throw failure }) }
    intentDetailsModel.open(repository, online && IntentFlow.state(ticket) != IntentState.Draft, online && command == null)
}

internal fun MainActivity.intentDetailActions(
    header: LinearLayout,
    flow: IntentFlow,
    ticket: JSONObject,
    command: JSONObject?,
    run: JSONObject?
) {
    statisticsButton(header, "intent", IntentFlow.field(ticket, "id"))
    val actions: MutableMap<String, Runnable> = LinkedHashMap<String, Runnable>()
    val draft = IntentFlow.state(ticket) == IntentState.Draft
    if (draft) {
        if (online && flow.editable(ticket)) {
            iconButton(
                header,
                R.drawable.ic_pencil_simple,
                "Entwurf bearbeiten",
                Runnable { beginDraftEdit(ticket) })
        }
        addDraftDeleteButton(header, flow, ticket)
        return
    }
    if (online) {
        if (flow.editable(ticket)) {
            iconButton(
                header,
                R.drawable.ic_pencil_simple,
                "Bearbeiten",
                Runnable { beginDraftEdit(ticket) })
            actions.put("Aus der Queue nehmen", Runnable { beginDraftEdit(ticket, false) })
        }
        if (IntentFlow.retryable(ticket, command)) actions.put(
            "Erneut ausführen",
            Runnable { retryIntent(ticket, command!!) })
        if (flow.supports("cancel-intent-v1") && IntentFlow.permits(
                ticket,
                "cancel"
            )
        ) actions.put(
            "Intent abbrechen",
            Runnable { showIntentStateConfirmation(ticket, false) })
    }
    if (run != null || IntentFlow.permits(ticket, "reopen")) actions.put(
        "OpenCode anzeigen",
        Runnable { session(run, ticket, Runnable { intentDetails(ticket) }) })
    val more = iconButton(header, R.drawable.ic_dots_three, "Weitere Intent-Aktionen", null)
    OverflowMenu.Companion.bind(more, Consumer { menu ->
        actions.forEach { (title: String, run: Runnable) -> menu.action(title, run) }
        intentActionMenu(menu!!, flow, ticket, true)
    })
}

internal fun MainActivity.addDraftDeleteButton(
    row: LinearLayout,
    flow: IntentFlow,
    ticket: JSONObject
) {
    if (!draftDeleteAvailable(flow, ticket)) return
    val delete = iconButton(
        row,
        R.drawable.ic_trash,
        "Intent löschen",
        Runnable { deleteDraft(flow, ticket) })
    delete.blocked = if (online) null else "Keine Verbindung zur Factory."
}

internal fun MainActivity.draftDeleteAvailable(flow: IntentFlow, ticket: JSONObject?): Boolean {
    return flow.supports("delete-intent-v2")
            || flow.supports("delete-inactive-intent-v1") && IntentFlow.field(
        ticket,
        "execution_command"
    ).isEmpty()
}

internal fun MainActivity.deleteDraft(flow: IntentFlow, ticket: JSONObject) {
    val fullDelete = flow.supports("delete-intent-v2")
    val id = ticket.optString("id")
    val blocked = if (online) pendingIntentWriteBlocker() else "Keine Verbindung zur Factory."
    if (blocked != null) {
        toast(blocked)
        return
    }
    compactConfirmation(
        "Intent löschen",
        "Diesen Entwurf endgültig löschen?",
        "Löschen",
        Runnable compactConfirmation@{
            if (!online) {
                toast("Keine Verbindung zur Factory.")
                return@compactConfirmation
            }
            val current = find("tickets", id)
            if (current == null || IntentFlow.state(current) != IntentState.Draft) {
                toast("Diese Aktion ist im aktuellen Intent-Zustand nicht verfügbar.")
                return@compactConfirmation
            }
            try {
                saveDraft()
                val body: JSONObject = newRequest()
                if (!fullDelete) body.put("expected_revision", ticket.getLong("revision"))
                    .put("execution_command", JSONObject.NULL)
                write(
                    "DELETE",
                    "/v1/tasks/" + id + (if (fullDelete) "/intent" else "/inactive"),
                    body,
                    editDraftKey(api().base, id)
                )
            } catch (failure: Exception) {
                toast("Entwurf konnte nicht gelöscht werden.")
            }
        })
}

internal fun MainActivity.intentActionMenu(
    menu: OverflowMenu,
    flow: IntentFlow,
    ticket: JSONObject,
    includeAccept: Boolean
) {
    menu.action(
        "Intent löschen", R.drawable.ic_trash, intentDeleteBlocker(flow, ticket),
        Runnable {
            compactConfirmation(
                "Intent löschen",
                "Der Intent wird entfernt. OpenCode-Verlauf und Dateien bleiben erhalten.",
                "Löschen",
                Runnable compactConfirmation@{
                    val blocked = intentDeleteBlocker(IntentFlow(snapshot), ticket)
                    if (blocked != null) {
                        toast(blocked)
                        return@compactConfirmation
                    }
                    intentAction(
                        "DELETE",
                        "/v1/tasks/" + ticket.optString("id") + "/intent",
                        null
                    )
                })
        })
    if (offlineRestartAvailable(ticket)) menu.action(
        "Auf anderem Runner neu starten …",
        Runnable { confirmOfflineRestart(ticket) })
    for (action in IntentAction.entries) {
        if (action == IntentAction.Accept) {
            if (includeAccept && IntentFlow.permits(ticket, "accept")) menu.action(
                action.label,
                R.drawable.ic_check_circle,
                intentActionBlocker(flow, ticket, action),
                Runnable { sendIntentAction(ticket, action) })
            continue
        }
        if (action == IntentAction.Implement && IntentFlow.discussionIntent(ticket) && flow.supports(
                "intent-discussion-v1"
            )
        ) continue
        menu.action(
            action.label + " …", 0, intentActionBlocker(flow, ticket, action),
            Runnable {
                compactConfirmation(
                    action.label,
                    action.help,
                    action.label,
                    Runnable { sendIntentAction(ticket, action) })
            })
    }
}

internal fun MainActivity.intentDeleteBlocker(flow: IntentFlow, ticket: JSONObject?): String? {
    if (intentStateIncompatible) return IncompatibleServer().message
    return flow.deleteBlocker(ticket, online, pendingIntentWriteBlocker())
}

internal fun MainActivity.intentActionBlocker(
    flow: IntentFlow,
    ticket: JSONObject?,
    action: IntentAction?
): String? {
    val blocked =
        if (intentStateIncompatible) IncompatibleServer().message else if (!online) "Keine Verbindung zur Factory." else if (!flow.supports(
                "intent-actions-v1"
            )
        ) "Die Factory-Version unterstützt diese Aktion noch nicht." else pendingIntentWriteBlocker()
    return if (blocked == null) flow.actionBlocker(ticket, action!!) else blocked
}

internal fun MainActivity.sendIntentAction(ticket: JSONObject, action: IntentAction) {
    if (intentActionBlocker(
            IntentFlow(snapshot),
            ticket,
            action
        ) != null || !compatibleIntentSnapshot(false)
    ) return
    val key = overviewCloseKey(ticket.optString("id"))
    try {
        val body: JSONObject = newRequest().put("expected_revision", ticket.getLong("revision"))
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
                failure.message ?: "Intent-Aktion konnte nicht ausgeführt werden."
            )
            animateOverviewUpdate()
        }
        toast("Intent-Aktion konnte nicht ausgeführt werden.")
    }
}

internal fun MainActivity.intentAcceptButton(): NavigationActionView {
    val button = iconButton(R.drawable.ic_check_circle, IntentAction.Accept.label, null)
    button.setLayoutParams(LinearLayout.LayoutParams(dp(44), dp(44)))
    return button
}

internal fun MainActivity.bindIntentAcceptButton(
    button: NavigationActionView,
    flow: IntentFlow,
    ticket: JSONObject?
) {
    val visible = IntentFlow.permits(ticket, "accept")
    button.setVisibility(if (visible) View.VISIBLE else View.GONE)
    if (!visible) {
        button.action = {}
        return
    }
    val action = IntentAction.Accept
    val blocked = intentActionBlocker(flow, ticket, action)
    button.action = {
        if (intentActionBlocker(flow, ticket, action) == null) sendIntentAction(
            ticket!!,
            action
        )
    }
    button.blocked = blocked
}

internal fun MainActivity.pendingIntentWriteBlocker(): String? {
    try {
        return if (vault.get("pending") == null) null else "Der vorherige Auftrag wird gerade abgeglichen."
    } catch (failure: Exception) {
        return "Der lokale Auftragsstatus ist nicht verfügbar."
    }
}

internal fun MainActivity.retryIntent(ticket: JSONObject, command: JSONObject) {
    try {
        write(
            "/v1/tasks/" + ticket.getString("id") + "/retry",
            newRequest().put("expected_revision", ticket.getLong("revision"))
                .put("previous_command", command.getString("id"))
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
            if (data == null) newRequest() else data.put(
                "request_id",
                UUID.randomUUID().toString()
            )
        )
    } catch (e: Exception) {
        toast("Intent-Aktion konnte nicht ausgeführt werden.")
    }
}

internal fun MainActivity.showIntentStateConfirmation(ticket: JSONObject, done: Boolean) {
    val title = if (done) "Als umgesetzt bestätigen" else "Intent abbrechen"
    val hint =
        if (done) "Bestätige nur, wenn die Änderungen bereits übernommen wurden. Der fehlgeschlagene Integrator-Lauf bleibt im Verlauf." else "Der Intent bleibt im Archiv. Ein laufender Auftrag wird zum Stopp aufgefordert."
    compactConfirmation(title, hint, if (done) "Bestätigen" else "Intent abbrechen", Runnable {
        try {
            intentAction(
                "PATCH",
                "/v1/tickets/" + ticket.getString("id"),
                JSONObject().put("expected_revision", ticket.getLong("revision"))
                    .put("status", if (done) "done" else "cancelled")
            )
        } catch (e: Exception) {
            toast("Intent-Status konnte nicht geändert werden.")
        }
    })
}

internal fun MainActivity.discussion(ticket: JSONObject?, action: String?) {
    try {
        if (!IntentFlow.permits(ticket, action) || !online) {
            toast("Diese Aktion ist im aktuellen Intent-Zustand nicht verfügbar.")
            return
        }
        write(
            "/v1/tasks/" + ticket!!.getString("id") + "/discussion",
            newRequest().put("action", action)
        )
    } catch (e: Exception) {
        toast("Diskussion konnte nicht geändert werden.")
    }
}

internal fun MainActivity.beginDraftEdit(
    ticket: JSONObject,
    keepQueued: Boolean = IntentFlow.state(ticket) != IntentState.Draft
) {
    try {
        if (vault.get("pending") != null) {
            deliveryNotice()
            return
        }
        val id = ticket.getString("id")
        val saved = vault.get(editDraftKey(api().base, id))
        val previous = IntentFlow.child(saved, "ticket")
        if (previous != null && previous.optLong("revision") != ticket.optLong("revision")) {
            draftConflict(ticket, previous, saved!!)
            return
        }
        val request = JSONObject().put("request_id", UUID.randomUUID().toString())
            .put("expected_revision", ticket.getLong("revision"))
        if (keepQueued) request.put("keep_queued", true)
        else if (saved != null && !IntentFlow.field(saved, "edit_token").isEmpty()) request.put(
            "edit_token",
            saved.getString("edit_token")
        )
        write("/v1/tasks/" + id + "/edit", request)
    } catch (e: Exception) {
        Log.w("YoloForge", "Draft could not be opened", e)
        toast("Entwurf konnte nicht geöffnet werden.")
    }
}

internal fun MainActivity.draftConflict(
    ticket: JSONObject,
    previous: JSONObject,
    saved: JSONObject
) {
    val started = generation
    loading("Der Serverstand des Entwurfs wird gerade geladen.")
    background(MainActivity.Work {
        val server = api().request("GET", "/v1/tasks/" + ticket.getString("id"), null)
        ui(Runnable ui@{
            if (generation != started) return@ui
            loading(false)
            screen(
                "Serverstand vergleichen",
                Runnable { intentDetails(ticket) },
                find("projects", ticket.optString("project_id"))
            )
            sectionLabel(page!!, "Lokaler Entwurf")
            text(saved.optString("prompt"))
            sectionLabel(page!!, "Serverstand")
            text(intentPrompt(server))
            button("Serverstand übernehmen", Runnable {
                try {
                    vault.put(editDraftKey(api().base, previous.getString("id")), null)
                    beginDraftEdit(server)
                } catch (e: Exception) {
                    toast("Serverstand konnte nicht übernommen werden.")
                }
            })
            if (IntentFlow(snapshot).editable(server)) {
                button("Lokalen Entwurf weiterbearbeiten", Runnable {
                    try {
                        vault.put(
                            editDraftKey(api().base, server.getString("id")),
                            JSONObject(saved.toString()).put("ticket", server)
                        )
                        beginDraftEdit(server)
                    } catch (e: Exception) {
                        toast("Lokaler Entwurf konnte nicht wieder geöffnet werden.")
                    }
                })
            }
        })
    })
}

internal fun MainActivity.intentModel(selection: JSONObject?, providerKey: String): String {
    return label(
        selection,
        providerKey,
        if (snapshot == null) null else snapshot!!.optJSONArray("_model_accesses")
    )
}
