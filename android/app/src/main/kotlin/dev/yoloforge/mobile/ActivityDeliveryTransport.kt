package dev.yoloforge.mobile

import android.os.SystemClock
import android.util.Log
import android.view.View
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.MainActivity.Companion.DISCUSSION_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.IMPLEMENTATION_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.MANUAL_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.QUEUED_PROMPT
import dev.yoloforge.mobile.SentDraft.matches
import dev.yoloforge.mobile.Updates.latest
import org.json.JSONObject

internal fun MainActivity.deliver(reason: String?, reconcile: Boolean) {
    if (!compatibleIntentSnapshot(false) || deliveryInFlight) return
    deliveryInFlight = true
    liveConversation?.handoffLink?.visibility = View.GONE
    nextDeliveryAttempt = SystemClock.elapsedRealtime() + 15000
    if (reason != null) loading(reason)
    val started = generation
    durableWork(
        background@{
            var attempted: String? = null
            try {
                val pending = vault.get("pending")
                if (pending == null) {
                    ui { message("") }
                    return@background
                }
                attempted = pending.getJSONObject("body").getString("request_id")
                val client = api()
                if (client.base != pending.getString("base")) return@background
                val path = pending.getString("path")
                val method = pending.optString("method", "POST")
                val route = DeliveryRoute(method, path)
                val result: JSONObject?
                val deliveryChange = path.endsWith("/prompt-delivery")
                if (deliveryChange)
                    ui {
                        deliveryFeedback.update(
                            pending.getJSONObject("body"),
                            DeliveryPhase.Sending,
                        )
                    }
                try {
                    result = Outbox(vault).send(client, reconcile, attempted)
                } catch (failure: Exception) {
                    Log.w("YoloForge", "Request delivery failed", failure)
                    val rejected = failure is HttpFailure && Outbox.rejected(failure.status)
                    val requestId = pending.getJSONObject("body").getString("request_id")
                    ui {
                        if (deliveryChange) {
                            deliveryFeedback.update(
                                pending.getJSONObject("body"),
                                DeliveryPhase.Failed,
                            )
                            return@ui
                        }
                        try {
                            if (client.base != api().base) return@ui
                        } catch (ignored: Exception) {
                            return@ui
                        }
                        if (
                            path.startsWith("/v1/tasks/") &&
                                path.endsWith("/action") &&
                                "accept" == pending.optJSONObject("body")?.optString("action")
                        ) {
                            val key =
                                client.base +
                                    ":" +
                                    path
                                        .split("/".toRegex())
                                        .dropLastWhile { it.isEmpty() }
                                        .toTypedArray()[3]
                            overviewDismissals.failed(
                                key,
                                failure.message ?: "Intent-Aktion konnte nicht ausgeführt werden.",
                            )
                            animateOverviewUpdate()
                        }
                        if (generation == started && reason != null) message("")
                        if (failure is IncompatibleServer) {
                            reportReadFailure(failure, "")
                        } else if (failure is HttpFailure && failure.status == 401) {
                            if (requestId != deliveryAuthNotice) {
                                deliveryAuthNotice = requestId
                                toast(
                                    "Die Anfrage bleibt gespeichert. Melde dich erneut bei derselben Factory an."
                                )
                            }
                        } else if (rejected) {
                            toast(route.rejection(this, failure.message))
                            if (generation == started && sessionPromptPath(path)) {
                                if (liveConversation != null) liveConversation!!.renderMessages()
                                refresh()
                            }
                            if (liveConversation != null && path.startsWith("/v1/questions/"))
                                liveConversation!!.answerRejected(path)
                        }
                    }
                    return@background
                }
                if (deliveryChange) {
                    ui {
                        deliveryFeedback.update(
                            pending.getJSONObject("body"),
                            DeliveryPhase.Accepted,
                        )
                        markSnapshotDirty()
                    }
                    return@background
                }
                if (
                    path.startsWith("/v1/tasks/") &&
                        path.endsWith("/action") &&
                        "accept" == pending.optJSONObject("body")?.optString("action")
                ) {
                    ui {
                        try {
                            if (client.base != api().base) return@ui
                        } catch (ignored: Exception) {
                            return@ui
                        }
                        val key =
                            client.base +
                                ":" +
                                path
                                    .split("/".toRegex())
                                    .dropLastWhile { it.isEmpty() }
                                    .toTypedArray()[3]
                        overviewDismissals.succeeded(key)
                        animateOverviewUpdate()
                        markSnapshotDirty()
                    }
                }
                if (route.agentCleanup) {
                    ui {
                        if (generation == started) {
                            loading(false)
                            if (
                                path.endsWith("/agents/engineer/cleanup") ||
                                    path.endsWith("/agents/engineer/reset")
                            ) {
                                if (liveConversation != null) liveConversation!!.requestSnapshot()
                                toast(getString(R.string.engineer_reset_saved))
                            } else if (path.endsWith("/agents/merger/cleanup")) {
                                if (mergerTimeline != null) mergerTimeline!!.page(0)
                            } else {
                                projectAgents(force = true)
                                toast("Aufräumauftrag gespeichert.")
                            }
                        }
                    }
                    return@background
                }
                if (route.mergerPrompt || route.mergerRetry) {
                    val submitted = pending.getJSONObject("body")
                    ui {
                        if (generation == started && reason != null) loading(false)
                        try {
                            if (client.base != api().base) return@ui
                            val active = mergerTimeline
                            if (route.mergerPrompt)
                                clearSentDraft(
                                    sessionDraftKey(client.base, path),
                                    submitted,
                                    submitted,
                                    "prompt",
                                )
                            if (
                                active != null &&
                                    path.startsWith("/v1/projects/" + active.project + "/merger/")
                            )
                                active.schedule(0)
                            toast(
                                if (route.mergerPrompt) "Früherer Integrator-Prompt eingereiht."
                                else "Integrator-Wiederholung angefordert."
                            )
                        } catch (failure: Exception) {
                            toast(
                                "Auftrag übermittelt. Der lokale Integrator-Entwurf konnte nicht abgeglichen werden."
                            )
                        }
                    }
                    return@background
                }
                if (path.startsWith("/v1/questions/")) {
                    ui {
                        if (generation == started && reason != null) loading(false)
                        if (liveConversation != null) liveConversation!!.requestSnapshot()
                        else if (generation == started) refresh()
                    }
                    return@background
                }
                if (
                    path.startsWith("/v1/tasks/") &&
                        path.endsWith("/discussion") &&
                        result != null &&
                        "implement" == pending.getJSONObject("body").optString("action")
                ) {
                    val id = result.optString("id")
                    if (path == "/v1/tasks/" + id + "/discussion") {
                        ui {
                            val live = liveConversation
                            val sameDiscussion =
                                live != null &&
                                    live.controls != null &&
                                    id == IntentFlow.field(live.controls!!.discussion, "id")
                            if (
                                generation != started ||
                                    (id != openTicket && !sameDiscussion) ||
                                    live != null && live.reply != null
                            ) {
                                if (generation == started && reason != null) loading(false)
                                markSnapshotDirty()
                                return@ui
                            }
                            session(
                                null,
                                result,
                                if (live == null)
                                    fun() {
                                        intentDetails(result)
                                    }
                                else live.back,
                                result.optLong("revision"),
                            )
                        }
                        return@background
                    }
                }
                val followUpChat = DirectAction.followUpChat(path)
                val converting = followUpChat != null
                if (
                    "DELETE" == method && path.startsWith("/v1/tasks/") && pending.has("draft_path")
                ) {
                    val key = pending.getString("draft_path")
                    ui {
                        try {
                            if (client.base != api().base) return@ui
                            if (composing && key == draftKey()) composing = false
                            vault.put(key, null)
                            toast("Entwurf gelöscht.")
                            if (!composing && generation == started) refresh()
                            else markSnapshotDirty()
                        } catch (failure: Exception) {
                            loading(false)
                            toast(
                                "Entwurf gelöscht. Die lokale Kopie konnte nicht entfernt werden."
                            )
                        }
                    }
                    return@background
                }
                if (
                    "/v1/tasks/submit" == path ||
                        "/v1/tasks/submit-with-model" == path ||
                        converting
                ) {
                    val directAction = DirectAction.confirmedFollowUp(pending)
                    if (directAction.isNotEmpty())
                        DevicePreferences.confirm(this@deliver, directAction)
                    val submitted = pending.getJSONObject("body")
                    val submission =
                        if (submitted.has("submission")) submitted.getJSONObject("submission")
                        else submitted
                    val task = submission.getJSONObject("task")
                    val attachments =
                        JSONObject()
                            .put("images", task.optJSONArray("images"))
                            .put("files", submission.optJSONArray("files"))
                    val targetProject = task.getString("project_id")
                    val key =
                        if (converting)
                            IntentDraftState.key(
                                client.base,
                                targetProject,
                                followUpChat,
                                null,
                                submitted.opt("message_id") as? String,
                            )
                        else if (task.isNull("id")) "draft:" + client.base + ":" + targetProject
                        else IntentDraftState.editKey(client.base, task.getString("id"))
                    ui {
                        try {
                            if (client.base != api().base) return@ui
                            val active = composing && key == draftKey()
                            if (active) saveDraft()
                            val submittedDraft =
                                JSONObject()
                                    .put("prompt", task.optString("prompt"))
                                    .put(
                                        "include_project_knowledge",
                                        submission.optBoolean("include_project_knowledge"),
                                    )
                                    .put("grill_me", submission.optBoolean("grill_me"))
                                    .put(
                                        "requested_runner",
                                        IntentFlow.field(
                                            submission.optJSONObject("runner_selection"),
                                            "runner_id",
                                        ),
                                    )
                                    .put("implementer", submitted.opt("implementer"))
                                    .put("local_mcps", submitted.opt("local_mcps"))
                            val cleared =
                                clearSentDraft(
                                    key,
                                    submittedDraft,
                                    attachments,
                                    "prompt",
                                    "include_project_knowledge",
                                    "grill_me",
                                    "requested_runner",
                                    "implementer",
                                    "local_mcps",
                                )
                            toast(
                                if (
                                    converting &&
                                        result != null &&
                                        IntentFlow.state(result) == IntentState.Done
                                )
                                    "Intent archiviert."
                                else if (submission.optBoolean("draft")) "Entwurf gespeichert."
                                else if (
                                    !task.isNull("id") &&
                                        submission.optString("edit_token").isEmpty()
                                )
                                    "Intent gespeichert."
                                else "Intent eingereiht."
                            )
                            if (active && cleared) {
                                composing = false
                                convertingDirect = null
                                convertingSource = null
                                if (pending.optBoolean("next_intent")) {
                                    // When submitting an existing draft, don't overwrite an
                                    // independent new-intent draft.
                                    val newKey = "draft:" + client.base + ":" + targetProject
                                    restoration.compose = true
                                    if (vault.get(newKey) != null)
                                        toast(
                                            "Der lokale Entwurf für dieses Projekt bleibt geöffnet."
                                        )
                                } else if (task.isNull("id")) {
                                    section = Section.INTENTS
                                }
                                refresh()
                            } else if (generation == started) {
                                if (!composing && inlineDrafts.isEmpty()) {
                                    refresh()
                                } else if (reason != null) {
                                    loading(false)
                                }
                            }
                            if (followUpChat != null) confirmChatArchive(followUpChat, client.base)
                        } catch (failure: Exception) {
                            if (generation == started) loading(false)
                            Log.w("YoloForge", "Could not clear submitted intent draft", failure)
                            toast(
                                "Intent übermittelt, der lokale Entwurf konnte nicht abgeglichen werden."
                            )
                        }
                    }
                    return@background
                }
                if (sessionPromptPath(path) && result != null) {
                    val queued: Boolean = path.endsWith(QUEUED_PROMPT)
                    val restartImplementation: Boolean = path.endsWith(IMPLEMENTATION_PROMPT)
                    val reopen = restartImplementation || path.endsWith(DISCUSSION_PROMPT)
                    check(
                        !(reopen &&
                            !(if (restartImplementation)
                                path == implementationPromptPath(result) &&
                                    IntentFlow.state(result) == IntentState.ImplementationQueued
                            else
                                path == discussionPromptPath(result) &&
                                    IntentFlow.discussionIntent(result)))
                    ) {
                        "Unexpected completed session prompt reply"
                    }
                    val manualCommand = result.optJSONObject("command")
                    val command =
                        if (reopen) ""
                        else if (queued) result.getString("command_id")
                        else if (path.endsWith(MANUAL_PROMPT))
                            (if (manualCommand == null) result else manualCommand).getString("id")
                        else IntentFlow.field(result, "current_command_id")
                    val sent = pending.getJSONObject("body")
                    val key: String =
                        sessionDraftKey(client.base, pending.optString("draft_path", path))
                    if (!pending.optString("draft_path", path).startsWith("/v1/directs/"))
                        clearSentDraft(key, sent, sent, "prompt")
                    ui {
                        if (
                            reopen &&
                                liveConversation != null &&
                                liveConversation!!.editor != null &&
                                key == liveConversation!!.editor!!.key
                        ) {
                            val live = liveConversation
                            openTicket = result.optString("id")
                            // A standalone session query stops returning the Intent as
                            // soon as its current command is detached from the old root.
                            live!!.followIntentScope(openTicket, live.run)
                            live.reopeningRevision = result.optLong("revision")
                            live.reopeningPrompt = sent
                            live.reopeningImplementation = restartImplementation
                            live.editor!!.delivered(key, sent)
                            live.normalEditorBlocker = live.reopeningBlocker()
                            if (live.editor!!.answerAction == null) live.showNormalPrompt()
                            live.update(intentFlow(), live.run, live.ticket, live.direct)
                            live.renderMessages()
                            live.request(true)
                            return@ui
                        }
                        if (
                            path.startsWith("/v1/directs/") &&
                                intentFlow().directPromptQueue(result)
                        )
                            rememberSentPrompt(sent.optString("request_id"), key, sent, false)
                        else if (
                            path.startsWith("/v1/directs/") && result.isNull("root_command_id")
                        )
                            preparingDirectPrompts.put(result.optString("id"), sent)
                        else if (!command.isEmpty())
                            rememberSentPrompt(
                                command,
                                key,
                                sent,
                                queued && !result.optBoolean("continuation"),
                            )
                        if (liveConversation != null && liveConversation!!.editor != null) {
                            if (!pending.optString("draft_path", path).startsWith("/v1/directs/"))
                                liveConversation!!.editor!!.delivered(key, sent)
                            if (
                                path.startsWith("/v1/directs/") &&
                                    result.optString("id") == liveConversation!!.directId &&
                                    liveConversation!!.direct != null &&
                                    liveConversation!!.direct!!.isNull("selection")
                            ) {
                                liveConversation!!.direct = result
                                liveConversation!!.updateDirect(intentFlow())
                            }
                            liveConversation!!.renderMessages()
                        }
                        if (generation == started) {
                            if (liveConversation != null) liveConversation!!.requestSnapshot()
                            else refresh()
                        }
                    }
                    return@background
                }
                if (route.directArchive && result != null) {
                    ui {
                        try {
                            if (client.base != api().base) return@ui
                        } catch (ignored: Exception) {
                            return@ui
                        }
                        if (generation == started && reason != null) loading(false)
                        markSnapshotDirty()
                        val live = liveConversation
                        if (DirectAction.closesChat(result, openDirect)) {
                            if (live?.directId == openDirect) {
                                live?.close()
                                liveConversation = null
                            }
                            openDirect = null
                            showSection()
                        } else if (live != null && live.directId == result.optString("id")) {
                            live.update(intentFlow(), live.run, null, result)
                            live.requestSnapshot()
                        }
                        toast(
                            if (result.optString("state") == "open") "Chat aus dem Archiv geholt."
                            else "Chat archiviert."
                        )
                    }
                    return@background
                }
                if (
                    "DELETE" == method &&
                        path.matches("/v1/directs/[^/]+".toRegex()) &&
                        result != null
                ) {
                    ui {
                        try {
                            if (client.base != api().base) return@ui
                        } catch (ignored: Exception) {
                            return@ui
                        }
                        if (generation == started && reason != null) loading(false)
                        markSnapshotDirty()
                        val onlyIfEmpty = pending.getJSONObject("body").optBoolean("only_if_empty")
                        if (UnusedChat.deleted(result, onlyIfEmpty)) {
                            val directs = snapshot?.optJSONArray("directs")
                            if (directs != null)
                                for (i in directs.length() - 1 downTo 0) {
                                    if (
                                        directs.optJSONObject(i)?.optString("id") ==
                                            result.optString("id")
                                    )
                                        directs.remove(i)
                                }
                            // Release navigation ownership before showSection can discard the old
                            // chat.
                            if (liveConversation?.directId == result.optString("id")) {
                                liveConversation?.close()
                                liveConversation = null
                            }
                        }
                        if (onlyIfEmpty) return@ui
                        if (generation == started && openDirect == result.optString("id")) {
                            openDirect = null
                            showSection()
                        }
                        toast("Chat gelöscht.")
                    }
                    return@background
                }
                if (ProjectSync.targetRemoval(method, path)) {
                    ui {
                        try {
                            if (client.base != api().base) return@ui
                        } catch (ignored: Exception) {
                            return@ui
                        }
                        if (generation == started && reason != null) loading(false)
                        val project =
                            path
                                .split("/".toRegex())
                                .dropLastWhile { it.isEmpty() }
                                .toTypedArray()[3]
                        if (project == projectId) {
                            syncStatus.showTargetsAfter("")
                            refreshProjectSync()
                            if (section == Section.SYNC) renderProjectSync()
                        }
                        toast("Registrierung entfernt. Dateien bleiben erhalten.")
                    }
                    return@background
                }
                if (path.endsWith("/session-options") && result != null) {
                    ui {
                        if (client.base != api().base) return@ui
                        if (
                            SessionModels.accept(
                                snapshot,
                                path,
                                pending.getJSONObject("body"),
                                result,
                            )
                        )
                            liveConversation?.renderMessages()
                        if (generation == started && reason != null) loading(false)
                        toast("Session-Einstellungen gespeichert.")
                    }
                    return@background
                }
                if ((route.releaseMutation || path == "/v1/directs") && result != null) {
                    ui {
                        if (reconcile && generation != started && path != "/v1/directs") return@ui
                        if (
                            path.endsWith("/release-agent") ||
                                path.endsWith("/project-engineer") ||
                                path == "/v1/directs"
                        ) {
                            if (
                                generation != started ||
                                    projectId != IntentFlow.field(result, "project_id")
                            ) {
                                if (generation == started) loading(false)
                                markSnapshotDirty()
                                if (
                                    path == "/v1/directs" &&
                                        UnusedChat.unused(result) &&
                                        vault.get(
                                            sessionDraftKey(
                                                client.base,
                                                "/v1/directs/${result.optString("id")}/prompt",
                                            )
                                        ) == null &&
                                        intentFlow().supports(UnusedChat.CAPABILITY) &&
                                        vault.get("pending") == null
                                ) {
                                    Outbox(vault)
                                        .prepare(
                                            client,
                                            "DELETE",
                                            "/v1/directs/${result.optString("id")}",
                                            newRequest().put("only_if_empty", true),
                                        )
                                    nextDeliveryAttempt = 0
                                    retry(null)
                                }
                                return@ui
                            }
                            openDirect = result.optString("id")
                            directSession(result)
                            return@ui
                        }
                        if (
                            "POST" == method &&
                                generation == started &&
                                path == "/v1/projects/" + projectId + "/releases"
                        ) {
                            loading(false)
                            openRelease(result.optString("id"), result)
                        } else if (
                            "DELETE" == method &&
                                releaseOutput != null &&
                                releaseOutput!!.path == path
                        ) {
                            loading(false)
                            releaseOutput!!.load()
                        } else refresh()
                        if (
                            route.releaseMutation &&
                                path.endsWith("/releases") &&
                                "running" == result.optString("status")
                        )
                            toast("Release-Auftrag angenommen.")
                    }
                    return@background
                }
                if (path.endsWith("/manual") || path.endsWith("/discussion")) {
                    ui {
                        if (reconcile && generation != started) return@ui
                        val flow = intentFlow()
                        val run = if (openRun == null) null else find("commands", openRun)
                        if (run != null) {
                            val latest = flow.latestRun(IntentFlow.root(run))
                            if (latest != null) openRun = latest.optString("id")
                        }
                        if (path.endsWith("/discussion"))
                            when (IntentFlow.field(pending.optJSONObject("body"), "action")) {
                                "close" -> toast("Diskussion abgeschlossen.")
                                "resume" -> toast("Diskussion fortgesetzt.")
                                "implement" -> toast("Umsetzung eingereiht.")
                            }
                        refresh()
                    }
                    return@background
                }
                if (path.startsWith("/v1/tasks/") && path.endsWith("/edit") && result != null) {
                    val ticket = result.getJSONObject("ticket")
                    var token = result.getString("edit_token")
                    val id = ticket.getString("id")
                    val queued = pending.getJSONObject("body").optBoolean("keep_queued")
                    check(
                        !(path != "/v1/tasks/" + id + "/edit" ||
                            (IntentFlow.state(ticket) == IntentState.Draft) == queued)
                    ) {
                        "Unexpected draft edit reply"
                    }
                    val key: String = IntentDraftState.editKey(client.base, id)
                    var saved = vault.get(key)
                    if (saved == null)
                        saved =
                            JSONObject()
                                .put("prompt", IntentText.prompt(ticket))
                                .put("images", ticket.optJSONArray("images"))
                                .put(
                                    "include_project_knowledge",
                                    result.optBoolean("include_project_knowledge"),
                                )
                    val restoreInterview = !saved.has("grill_me") && result.optBoolean("grill_me")
                    if (restoreInterview) saved.put("grill_me", true)
                    if (queued) token = ""
                    val editToken = token
                    if (!queued || saved.optJSONObject("ticket") == null)
                        vault.put(key, saved.put("ticket", ticket).put("edit_token", editToken))
                    else if (restoreInterview) vault.put(key, saved)
                    ui {
                        if (reconcile && (generation != started || composing)) return@ui
                        loadedView?.fullIntent = ticket
                        compose(ticket, editToken)
                    }
                    return@background
                }
                ui {
                    if (
                        reconcile && (generation != started || composing || !inlineDrafts.isEmpty())
                    )
                        return@ui
                    if (route.create || "PATCH" == method) {
                        projectConfiguration.savedEditor(
                            client.base + path,
                            IntentFlow.field(pending.optJSONObject("body"), "request_id"),
                        )
                    }
                    if (route.create && result != null) {
                        projectConfiguration.created(
                            client.base,
                            IntentFlow.field(pending.optJSONObject("body"), "request_id"),
                        )
                        selectProject(result.optString("id"))
                        try {
                            vault.put(
                                "project-choice:" + client.base,
                                JSONObject().put("id", projectId),
                            )
                        } catch (e: Exception) {
                            toast("Projektauswahl konnte nicht gespeichert werden.")
                        }
                    }
                    refresh()
                    if (route.projectMutation && !path.endsWith("/pause"))
                        toast(
                            if (route.create) "Projekt hinzugefügt."
                            else if ("DELETE" == method) "Projekt gelöscht."
                            else "Projekt gespeichert."
                        )
                }
            } finally {
                ui {
                    deliveryInFlight = false
                    liveConversation?.refreshPromptAvailability()
                    val next = vault.get("pending")
                    if (
                        next != null &&
                            (nextDeliveryAttempt == 0L &&
                                next.optJSONObject("body")?.optBoolean("only_if_empty") == true ||
                                attempted != null &&
                                    next.optJSONObject("body")?.optString("request_id") !=
                                        attempted)
                    )
                        retry(null)
                    if (connectionView != null) renderConnectionState()
                }
            }
        }
    )
}
