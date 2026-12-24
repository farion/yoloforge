package dev.yoloforge.mobile

import androidx.core.view.isNotEmpty

import android.content.Intent
import android.os.SystemClock
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Companion.TAB_LIST_GAP
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.PromptDelivery.target
import dev.yoloforge.mobile.SentDraft.matches
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal fun MainActivity.emptyList(list: LinearLayout, message: String?) {
    collectionContent(list, listOf(message.orEmpty())) { CollectionMessage(message.orEmpty()) }
}

internal fun MainActivity.offlineRestartAvailable(ticket: JSONObject?): Boolean {
    return online && ticket != null && snapshot != null && snapshot!!.optBoolean("_runner_offline")
            && ticket.optString("id") == IntentFlow.field(
        snapshot!!.optJSONObject("_query"),
        "intent"
    )
}

internal fun MainActivity.confirmOfflineRestart(ticket: JSONObject) {
    compactConfirmation(
        "Neustart bestätigen",
        "Der ursprüngliche Runner ist offline. Der Neustart verwendet einen bestätigten Checkpoint oder den verfügbaren Projektstand. Nur auf dem Original-Runner vorhandene Änderungen und die native Session werden nicht übertragen.",
        "Neu starten", Runnable {
            try {
                intentAction(
                    "POST", "/v1/tasks/" + ticket.getString("id") + "/restart-offline",
                    JSONObject().put("expected_revision", ticket.getLong("revision"))
                )
            } catch (failure: Exception) {
                toast("Neustart konnte nicht angefordert werden.")
            }
        })
}

internal fun MainActivity.renderIntentRecovery(
    target: LinearLayout,
    recovery: IntentRecovery,
    ticket: JSONObject
) {
    val p = recovery.problem()
    sectionLabel(target, "Problem")
    val reason = p.optString("reason")
    collectionContent(target, listOf(reason)) { IntentLiteralScreen(reason) }
    if (!recovery.active()) return
    val mcp = p.optJSONObject("mcp")
    if (mcp != null) {
        val hint = "MCP-Einstellungen lassen sich am Desktop öffnen."
        collectionContent(target, listOf(hint)) { IntentLiteralScreen(hint, FactoryStyle.MUTED) }
        if (mcp.optBoolean("optional")) collectionAction(target, "Ohne dieses MCP starten", Runnable {
            try {
                intentAction(
                    "POST",
                    "/v1/tasks/" + ticket.getString("id") + "/skip-blocked-mcp",
                    JSONObject()
                        .put("expected_revision", ticket.getLong("revision"))
                        .put("previous_command", p.getString("command_id"))
                        .put("mcp_id", mcp.getString("id"))
                )
            } catch (e: Exception) {
                toast("MCP konnte nicht abgewählt werden.")
            }
        })
    }
    val suggested = when (p.optString("solution")) {
        "continue_session" -> "In derselben Session fortsetzen"
        "retry_workspace" -> "Worktree erneut vorbereiten"
        "reassign_session" -> "Andere Session wählen lassen"
        "retry_integration" -> "Merge erneut starten"
        else -> ""
    }
    if (!suggested.isEmpty()) {
        val hint = "Vorschlag: $suggested"
        collectionContent(target, listOf(hint)) { IntentLiteralScreen(hint, FactoryStyle.MUTED) }
        collectionAction(
            target,
            "Lösung annehmen",
            Runnable {
                compactConfirmation(
                    "Lösung annehmen",
                    suggested,
                    "Annehmen",
                    Runnable { problemAction(ticket, p, "accept-solution") })
            })
    } else if (recovery.retry()) collectionAction(
        target,
        "Erneut einreihen",
        Runnable { retryIntent(ticket, recovery.command()!!) })
    if (recovery.done()) collectionAction(
        target,
        "Als umgesetzt bestätigen",
        Runnable { showIntentStateConfirmation(ticket, true) })
    if (recovery.cancel()) collectionAction(
        target,
        "Intent abbrechen",
        Runnable { showIntentStateConfirmation(ticket, false) })
    if (recovery.draft()) collectionAction(target, "Zurück zum Entwurf", Runnable {
        compactConfirmation(
            "Zurück zum Entwurf",
            "Der Runner verwirft die alte Session und ihren Worktree. Prompt, Anhänge und bereits übernommene Änderungen bleiben erhalten.",
            "Zurücksetzen", Runnable { problemAction(ticket, p, "return-to-draft") })
    })
}

internal fun MainActivity.problemAction(ticket: JSONObject, problem: JSONObject, action: String?) {
    try {
        intentAction(
            "POST", "/v1/tasks/" + ticket.getString("id") + "/" + action, JSONObject()
                .put("expected_revision", ticket.getLong("revision"))
                .put("previous_command", problem.getString("command_id"))
        )
    } catch (e: Exception) {
        toast("Lösung konnte nicht angefordert werden.")
    }
}

internal fun MainActivity.permission(q: JSONObject, decision: String?) {
    try {
        sendAnswer(q, JSONObject().put("decision", decision))
    } catch (e: Exception) {
        message(e.message)
    }
}

@Throws(JSONException::class)
internal fun MainActivity.answerRequest(q: JSONObject, answer: JSONObject?): JSONObject {
    return newRequest().put("expected_revision", q.getLong("revision")).put("answer", answer)
}

@Throws(Exception::class)
internal fun MainActivity.sendAnswer(
    q: JSONObject,
    answer: JSONObject?,
    pictures: MutableList<JSONObject> = mutableListOf<JSONObject>()
) {
    val flow = IntentFlow(snapshot)
    var ticket =
        flow.sessionIntent(IntentFlow.root(flow.find("commands", q.optString("command_id"))))
    val clarification = flow.find(
        "tickets",
        IntentFlow.field(IntentFlow.child(q.optJSONObject("external"), "payload"), "ticket_id")
    )
    if (IntentFlow.intentClarification(q, clarification)) ticket = clarification
    if (ticket != null && !IntentFlow.permits(ticket, "answer")) {
        toast("Der Intent-Zustand erlaubt derzeit keine Antwort.")
        return
    }
    val body = answerRequest(q, answer)
    if (!pictures.isEmpty()) body.put("images", JSONArray(pictures))
    write("/v1/questions/" + q.getString("id") + "/answer", body)
    if (liveConversation != null) liveConversation!!.renderMessages()
}

@Throws(Exception::class)
internal fun MainActivity.write(path: String, body: JSONObject) {
    write("POST", path, body)
}

@Throws(Exception::class)
internal fun MainActivity.write(
    method: String,
    path: String,
    body: JSONObject,
    draftPath: String? = null,
    initialChatPrompt: String? = null
): Boolean {
    if (!compatibleIntentSnapshot(false)) {
        toast(IncompatibleServer().message)
        return false
    }
    if (!Outbox.canEnqueue(vault.get("pending"), api().base, method, path)) {
        deliveryNotice()
        return false
    }
    if ("POST" == method && path.startsWith("/v1/directs/") && path.endsWith("/prompt")) Log.i(
        "YoloForge",
        "direct_start event=sent client=android command=" + body.getString("request_id") + " at_ms=" + System.currentTimeMillis()
    )
    Outbox(vault).prepare(api(), method, path, body, draftPath, initialChatPrompt = initialChatPrompt)
    if (path == "/v1/projects" || path.startsWith("/v1/projects/")) {
        val reason = if (path == "/v1/projects")
            "Das Projekt wird gerade angelegt."
        else
            if (path.endsWith("/pause"))
                if (body.optBoolean("paused")) "Das Projekt wird gerade pausiert." else "Das Projekt wird gerade fortgesetzt."
            else
                if (releaseMutationPath(path))
                    "Der Release-Auftrag wird gerade übermittelt."
                else
                    if (ProjectAutomation.mergerPrompt(path) || ProjectAutomation.mergerRetry(
                            path
                        )
                    )
                        "Der Integrator-Auftrag wird gerade übermittelt."
                    else
                        if (ProjectSync.targetRemoval(method, path))
                            "Die Registrierung der lokalen Kopie wird gerade entfernt."
                        else
                            if (path.contains("/runner-checkouts/") && path.endsWith("/integrate"))
                                "Die Übernahme wird an die Factory übermittelt."
                            else if ("DELETE" == method) "Das Projekt wird gerade gelöscht." else "Die Projekteinstellungen werden gerade gespeichert."
        retry(reason)
    } else retry(
        if ("accept" == body.optString("action") || sessionPromptPath(path) || liveConversation != null && path.startsWith(
                "/v1/questions/"
            )
        )
            null
        else
            "Der gespeicherte Auftrag wird gerade übermittelt."
    )
    return true
}

internal fun MainActivity.deliveryNotice() {
    try {
        val pending = vault.get("pending")
        if (pending != null && api().base != pending.getString("base")) {
            toast(
                "Verbinde dich mit der Factory der gespeicherten Anfrage: " + pending.getString(
                    "base"
                )
            )
            return
        }
    } catch (ignored: Exception) {
    }
    if (!online) toast("Der Auftrag bleibt gespeichert. Stelle die Verbindung zur Factory wieder her.")
}

@Throws(Exception::class)
internal fun MainActivity.clearSentDraft(
    key: String,
    content: JSONObject,
    attachments: JSONObject,
    vararg fields: String
): Boolean {
    synchronized(Vault::class.java) {
        val draft = vault.get(key)
        if (!matches(draft, content, attachments, *fields)) return false
        vault.put(key, null)
        return true
    }
}

internal fun MainActivity.reconcileDelivery(endpoint: String, reconnected: Boolean): Boolean {
    if (!compatibleIntentSnapshot(false) || deliveryInFlight || !reconnected && SystemClock.elapsedRealtime() < nextDeliveryAttempt) return false
    try {
        val pending = vault.get("pending")
        if (pending == null || (endpoint != pending.optString("base")) || (endpoint != api().base)) return false
        deliver(null, true)
        return true
    } catch (failure: Exception) {
        Log.w("YoloForge", "Could not read saved request", failure)
        return false
    }
}

internal fun MainActivity.retry(reason: String?) {
    deliver(reason, false)
}
