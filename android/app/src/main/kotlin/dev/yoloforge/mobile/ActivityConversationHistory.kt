package dev.yoloforge.mobile

import android.content.Intent
import android.graphics.Paint
import android.os.SystemClock
import android.util.Log
import android.view.View
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ConversationHistory.sources
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.TranscriptAnchors.capture
import dev.yoloforge.mobile.Updates.latest
import java.util.stream.Collectors
import org.json.JSONObject

@JvmOverloads
internal fun ActivityConversation.request(force: Boolean, cachedFirst: Boolean = false) {
    with(this@request.owner) {
        with(this@request) {
            if (liveConversation != this) return
            stop()
            forceNext = forceNext or force
            if (!foreground || archiveImageDialog != null) return
            if (inFlight) return
            if (olderRequested) {
                readOlder()
                return
            }
            val manual = forceNext
            forceNext = false
            val active =
                activityRow.active() || IntentFlow.live(run) || reply != null || reopeningRevision > 0 || integrator || showingOrchestrator()
            // A known Overview run can load its first history page from cached metadata.
            val readSnapshot = snapshotNext || manual || !cachedFirst && (!eventUpdates.connected()
                    || active && SystemClock.elapsedRealtime() - snapshotReadAt >= 5000)
            snapshotNext = false
            val cached = snapshot
            inFlight = true
            val ticketId = openTicket
            val selectedId = selected
            val readLog =
                integrator && (manual || SystemClock.elapsedRealtime() >= integrationLogReadAt)
            val showIntent = intentPane == IntentPane.INTENT
            val showOrchestrator = intentPane == IntentPane.ORCHESTRATOR
            if (showingOrchestrator() && (manual || SystemClock.elapsedRealtime() >= integrationLogReadAt)) {
                intentReadError = ""
                renderPassive()
            }
            val priorPayload = intentPayload
            val priorSettings = intentSettings
            val priorMcpChoices = intentMcpChoices
            val priorSettingsUnavailable = intentSettingsUnavailable
            val priorError = intentReadError
            val logReadAt = integrationLogReadAt
            val followSelected = follow
            val restartRevision = reopeningRevision
            val restartImplementation = reopeningImplementation
            reads.submit(Runnable submit@{
                try {
                    val client = api()
                    var refreshed: JSONObject? = null
                    if (readSnapshot || cached == null) try {
                        refreshed = loadSnapshot(client)
                    } catch (failure: Exception) {
                        if (failure is IncompatibleServer || cached == null || manual) throw failure
                        Log.w(
                            "YoloForge",
                            "OpenCode snapshot refresh failed; using cached state",
                            failure
                        )
                    }
                    val fresh: JSONObject = (if (refreshed == null) cached else refreshed)!!
                    val snapshotLoaded = refreshed != null
                    val flow = IntentFlow(fresh)
                    val observedDirect =
                        if (directId == null) null else flow.find("directs", directId)
                    val currentTicket =
                        if (ticketId == null) null else flow.find("tickets", ticketId)
                    val waitingForRun = directId == null && selectedId!!.isEmpty()
                    var observed =
                        if (waitingForRun) (if (implementationRevision >= 0) flow.implementationAfter(
                            currentTicket,
                            implementationRevision
                        ) else if (currentTicket == null) null else flow.currentRun(currentTicket)) else if (directId == null) flow.find(
                            "commands",
                            selectedId!!
                        ) else directConversationRun(flow, observedDirect)
                    if (followSelected && directId == null && observed != null) observed =
                        flow.latestRun(IntentFlow.root(observed))
                    val restartedRun =
                        if (restartRevision > 0 && currentTicket != null && currentTicket.optLong("revision") >= restartRevision)
                            flow.find(
                                "commands",
                                IntentFlow.field(currentTicket, "execution_command")
                            )
                        else
                            null
                    val restartStarted =
                        if (restartImplementation) IntentFlow.agent(restartedRun) && !IntentFlow.discussion(
                            restartedRun
                        ) && "Implementer" == IntentFlow.runRole(restartedRun) else IntentFlow.discussion(
                            restartedRun
                        )
                    if (restartStarted) observed = restartedRun
                    val merger =
                        if (integrator && currentTicket != null) flow.integrationTab(currentTicket) else null
                    val latest = if (integrator) (if (merger == null) null else merger.shown(null)!!
                        .run()) else observed
                    val orchestrator =
                        showOrchestrator || !showIntent && !integrator && restartRevision == 0L && currentTicket != null && (latest == null || RunPhase.of(
                            latest
                        ) == RunPhase.ORCHESTRATOR)
                    if (currentTicket != null && (showIntent || orchestrator)) {
                        var payload = priorPayload
                        var settings = priorSettings
                        var log: JSONObject? = null
                        var mcpChoices = priorMcpChoices
                        var settingsUnavailable = priorSettingsUnavailable
                        var error = priorError
                        val revision = currentTicket.optLong("revision")
                        val refreshLog =
                            orchestrator && (manual || SystemClock.elapsedRealtime() >= logReadAt)
                        try {
                            if (showIntent && (manual || error.isEmpty())) {
                                error = ""
                                if (manual || payload == null || payload.optLong("revision") < revision) payload =
                                    client.request("GET", "/v1/tasks/" + ticketId, null)
                                if (manual || (!settingsUnavailable && (settings == null || settings.optLong(
                                        "revision"
                                    ) < revision))
                                ) {
                                    settings =
                                        client.optionalObject("/v1/tasks/" + ticketId + "/settings")
                                    settingsUnavailable = settings == null
                                }
                                if (settings != null && settings.optJSONArray("local_mcps") != null && settings.optJSONArray(
                                        "local_mcps"
                                    ).length() > 0 && (manual || mcpChoices == null)
                                ) mcpChoices = client.array("/v1/mcp/local/choices")
                            } else if (refreshLog) {
                                log = readIntentLog(client, ticketId, "orchestrator", 0)
                                error = ""
                            }
                        } catch (cancelled: InterruptedException) {
                            return@submit
                        } catch (failure: Exception) {
                            error =
                                if (showIntent) "Intent-Details konnten nicht vollständig geladen werden." else "Orchestrator-Verlauf konnte nicht geladen werden."
                        }
                        val loadedPayload = payload
                        val loadedSettings = settings
                        val loadedLog = log
                        val loadedMcpChoices = mcpChoices
                        val loadedSettingsUnavailable = settingsUnavailable
                        val readError = error
                        ui(Runnable ui@{
                            if (liveConversation != this || !foreground) {
                                finish()
                                return@ui
                            }
                            if (snapshotLoaded) {
                                loadingIntentContext = false
                                snapshotReadAt = SystemClock.elapsedRealtime()
                                val previous = snapshot
                                setSnapshot(fresh)
                                updateSnapshotEvents(fresh, previous)
                                if (!online) setOnline(true)
                            }
                            intentPayload = loadedPayload
                            intentSettings = loadedSettings
                            intentReadError = readError
                            intentMcpChoices = loadedMcpChoices
                            intentSettingsUnavailable = loadedSettingsUnavailable
                            if (refreshLog) {
                                integrationLogReadAt = SystemClock.elapsedRealtime() + 5000
                                if (loadedLog != null) mergeIntegrationLog(loadedLog, 0)
                            }
                            update(
                                flow,
                                if (showOrchestrator) null else latest,
                                currentTicket,
                                null
                            )
                            finish()
                        })
                        return@submit
                    }
                    val archiveSources: List<String> =
                        sources(flow, latest, currentTicket, integrator)
                    val sources: MutableSet<String> = HashSet<String>(archiveSources)
                    sources.add(IntentFlow.field(latest, "id"))
                    var details: List<JSONObject>? = null
                    try {
                        details = questionDetails.read(
                            client, flow.list("questions"), sources,
                            null, snapshotLoaded
                        )
                    } catch (failure: Exception) {
                        Log.w("YoloForge", "OpenCode question details read failed", failure)
                    }
                    val loadedQuestions = details
                    ui(Runnable ui@{
                        if (liveConversation != this || !foreground || archiveImageDialog != null) {
                            snapshotNext = snapshotNext or readSnapshot
                            return@ui
                        }
                        if (snapshotLoaded) {
                            loadingIntentContext = false
                            intentStateIncompatible = false
                            snapshotReadAt = SystemClock.elapsedRealtime()
                            val previous = snapshot
                            setSnapshot(fresh)
                            updateSnapshotEvents(fresh, previous)
                            showReleaseFailures(client.base, fresh)
                            if (!online) setOnline(true)
                        }
                        if (direct != null && observedDirect != null && direct!!.isNull("selection") != observedDirect.isNull(
                                "selection"
                            )
                        ) {
                            directSession(observedDirect)
                            return@ui
                        }
                        if (restartRevision > 0 && reopeningRevision == restartRevision && (restartStarted || currentTicket != null && IntentFlow.state(
                                currentTicket
                            ) == IntentState.Cancelled)
                        ) {
                            if (restartStarted) {
                                followIntentScope(ticketId, latest)
                                if (reopeningPrompt != null && editor != null) rememberSentPrompt(
                                    latest!!.optString("id"),
                                    editor!!.key,
                                    reopeningPrompt!!,
                                    false
                                )
                            }
                            reopeningRevision = 0
                            reopeningPrompt = null
                        }
                        if ((waitingForRun || restartStarted) && latest != null) {
                            if (waitingForRun && showingOrchestrator()) {
                                session(latest, currentTicket, back)
                                return@ui
                            }
                            selected = latest.optString("id")
                            follow = followsRun(flow, latest, currentTicket)
                        } else if (followSelected && directId == null && latest != null) selected =
                            latest.optString("id")
                        if (loadedQuestions != null) {
                            displayedQuestions = loadedQuestions
                            questionReadFailed = false
                        } else if (manual || !questionReadFailed) {
                            questionReadFailed = true
                            toast("Rückfrage konnte nicht geladen werden. Aktualisiere die Session.")
                        }
                        if (latest != null || observedDirect != null || (integrator || waitingForRun) && currentTicket != null) update(
                            flow,
                            latest,
                            currentTicket,
                            observedDirect
                        )
                    })
                    var rows: ConversationHistory.Page? = null
                    try {
                        rows = history.read(
                            client, archiveSources.stream()
                                .filter { id ->
                                    "pending" != IntentFlow.field(
                                        flow.find(
                                            "commands",
                                            id
                                        ), "state"
                                    )
                                }
                                .collect(Collectors.toList()), manual,
                            if ("accepted" == IntentFlow.field(latest, "state")) IntentFlow.field(
                                latest,
                                "id"
                            ) else "", integrator)
                    } catch (cancelled: InterruptedException) {
                        return@submit
                    } catch (failure: Exception) {
                        Log.w("YoloForge", "OpenCode history read failed", failure)
                    }
                    val loaded = rows
                    val archiveCommand = IntentFlow.field(latest, "id")
                    var childPage: JSONObject? = null
                    if (!archiveCommand.isEmpty() && flow.supports("subagent-archives-v1")) {
                        try {
                            childPage =
                                client.optionalObject("/v1/commands/" + archiveCommand + "/subagents")
                        } catch (failure: Exception) {
                            Log.w("YoloForge", "Subagent list read failed", failure)
                        }
                    }
                    val children = childPage
                    var automationView: JSONObject? = null
                    if (observedDirect != null && observedDirect.optBoolean("release_agent")) try {
                        automationView = client.request(
                            "GET",
                            "/v1/projects/" + observedDirect.getString("project_id") + "/releases",
                            null
                        )
                    } catch (failure: Exception) {
                        Log.w("YoloForge", "Project Engineer timeline read failed", failure)
                    }
                    val observedAutomation = automationView
                    var log: JSONObject? = null
                    if (readLog) try {
                        log = readIntentLog(client, ticketId, "integrator", 0)
                    } catch (failure: Exception) {
                        Log.w("YoloForge", "Integrator log read failed", failure)
                    }
                    val observedLog = log
                    ui(Runnable ui@{
                        if (liveConversation != this || !foreground || archiveImageDialog != null) {
                            finish()
                            return@ui
                        }
                        if (observedAutomation != null) {
                            automation = ProjectAutomation.engineerTimeline(observedAutomation)
                            automationKey = automation.stream()
                                .map<String> { entry -> entry!!.kind + ":" + entry.value }
                                .collect(Collectors.joining("\n"))
                            if (validationOutput != null) validationOutput!!.refresh(
                                observedAutomation
                            )
                            if (releaseOutput != null && releaseOutput!!.running()) releaseOutput!!.load()
                        }
                        if (readLog) {
                            integrationLogReadAt = SystemClock.elapsedRealtime() + 5000
                            integrationLogFailed = observedLog == null
                            if (observedLog != null) mergeIntegrationLog(observedLog, 0)
                        }
                        var firstEntries = false
                        if (loaded != null) {
                            applyHistory(loaded)
                            failed = false
                            firstEntries = initialHistory && !lastMessages.isEmpty()
                            if (firstEntries) initialHistory = false
                        } else {
                            failed = true
                            viewport.showLoading(false)
                            renderMessages()
                        }
                        if (!loadingOlder && (manual || firstEntries && (savedViewport == null || savedViewport!!.following))) scrollToEnd()
                        if (children != null || archiveCommand != subagentCommand) showSubagents(
                            archiveCommand,
                            children
                        )
                        finish()
                    })
                } catch (failure: Exception) {
                    Log.w("YoloForge", "OpenCode refresh failed", failure)
                    ui(Runnable ui@{
                        if (liveConversation == this && foreground && (manual || !failed)) {
                            viewport.showLoading(false)
                            reportReadFailure(failure, "OpenCode konnte nicht aktualisiert werden.")
                            failed = true
                        }
                        finish()
                    })
                }
            })

        }
    }
}

internal fun ActivityConversation.returnToMain(): Runnable {
    with(this@returnToMain.owner) {
        with(this@returnToMain) {
            val currentRun = run
            val currentTicket = ticket
            val currentDirect = direct
            return Runnable {
                if (currentDirect != null) directSession(currentDirect) else session(
                    currentRun,
                    currentTicket,
                    back,
                    -1,
                    integrator,
                    intentPane
                )
            }

        }
    }
}

internal fun ActivityConversation.showSubagents(command: String, list: JSONObject?) {
    with(this@showSubagents.owner) {
        with(this@showSubagents) {
            subagentCommand = command
            subagents.removeAllViews()
            val count = if (list == null) 0 else list.optInt("count")
            subagents.setVisibility(if (count == 0) View.GONE else View.VISIBLE)
            if (count == 0) return
            collectionAction(subagents, "+ " + count + " Subagents", Runnable {
                chooseSubagent(
                    command,
                    list!!,
                    returnToMain(),
                    false
                )
            })

        }
    }
}

internal fun ActivityConversation.finish() {
    with(this@finish.owner) {
        with(this@finish) {
            inFlight = false
            if (liveConversation != this || !foreground) return
            if (showingOrchestrator()) renderPassive()
            if (olderRequested) readOlder() else if (forceNext || snapshotNext) request(false) else if (online) connectionHandler.postDelayed(
                poll,
                2000
            )

        }
    }
}

internal fun ActivityConversation.applyHistory(loaded: ConversationHistory.Page) {
    with(this@applyHistory.owner) {
        with(this@applyHistory) {
            historyReady = true
            lastMessages = loaded.messages()
            hasOlder = loaded.hasOlder()
            confirmedEmpty = loaded.confirmedEmpty()
            displayedPrompts = loaded.prompts()
            updateOlderLink()
            renderMessages()
            restoreSavedViewport()

        }
    }
}

internal fun ActivityConversation.updateOlderLink() {
    with(this@updateOlderLink.owner) {
        with(this@updateOlderLink) {
            olderLink.setVisibility(if (loadingOlder || hasOlder || integrationBefore > 0) View.VISIBLE else View.GONE)
            olderLink.show(getString(R.string.load_older_entries),
                if (loadingOlder) "Ältere Einträge werden gerade geladen."
                else if (!online) "Keine Verbindung zur Factory." else null, Runnable { loadOlder() }, loadingOlder)

        }
    }
}

internal fun ActivityConversation.loadOlder() {
    with(this@loadOlder.owner) {
        with(this@loadOlder) {
            if (!online || (!hasOlder && integrationBefore == 0L) || loadingOlder) return
            loadingOlder = true
            olderRequested = true
            updateOlderLink()
            if (!inFlight) readOlder()

        }
    }
}

internal fun ActivityConversation.readOlder() {
    with(this@readOlder.owner) {
        with(this@readOlder) {
            connectionHandler.removeCallbacks(poll)
            inFlight = true
            olderRequested = false
            val before = integrationBefore
            val ticketId = openTicket
            val orchestrator = showingOrchestrator()
            reads.submit(Runnable submit@{
                var loaded: ConversationHistory.Page? = null
                try {
                    if (!orchestrator) loaded = history.older(api())
                } catch (cancelled: InterruptedException) {
                    return@submit
                } catch (failure: Exception) {
                    Log.w("YoloForge", "Older OpenCode history read failed", failure)
                }
                val result = loaded
                var log: JSONObject? = null
                if (before > 0) try {
                    log = readIntentLog(
                        api(),
                        ticketId,
                        if (orchestrator) "orchestrator" else "integrator",
                        before
                    )
                } catch (failure: Exception) {
                    Log.w("YoloForge", "Older Integrator log read failed", failure)
                }
                val olderLog = log
                ui(Runnable ui@{
                    if (liveConversation != this) return@ui
                    val anchor = transcriptAnchor()
                    val restoring =
                        savedViewport != null && !savedViewport!!.following && !viewportRestored
                    loadingOlder = false
                    if (anchor != null) scroll.pauseFollowing()
                    if (olderLog != null) mergeIntegrationLog(olderLog, before)
                    if (orchestrator) {
                        updateOlderLink()
                        renderPassive()
                    } else if (result != null) applyHistory(result) else {
                        updateOlderLink()
                        renderMessages()
                    }
                    if (!restoring) restoreTranscriptAnchor(anchor)
                    if (foreground && (!orchestrator && result == null || before > 0 && olderLog == null)) toast(
                        "Ältere Einträge konnten nicht geladen werden. Bitte „Ältere Einträge laden“ erneut wählen. Der bisherige Verlauf bleibt erhalten."
                    )
                    finish()
                })
            })

        }
    }
}

@Throws(Exception::class)
internal fun ActivityConversation.readIntentLog(
    client: Api,
    ticketId: String?,
    role: String?,
    before: Long
): JSONObject {
    with(this@readIntentLog.owner) {
        with(this@readIntentLog) {
            return client.request(
                "GET",
                "/v1/tasks/" + ticketId + "/agent-log/" + role + (if (before == 0L) "" else "?before=" + before),
                null
            )

        }
    }
}

internal fun ActivityConversation.mergeIntegrationLog(page: JSONObject, before: Long) {
    with(this@mergeIntegrationLog.owner) {
        with(this@mergeIntegrationLog) {
            if (before > 0 || integrationLog.isEmpty()) integrationBefore =
                page.optLong("next_before")
            for (entry in records(page.optJSONArray("entries"))) {
                val previous = integrationLog.put(entry.optLong("sequence"), entry)
                if (previous == null || previous.toString() != entry.toString()) integrationLogVersion++
            }
            updateOlderLink()

        }
    }
}

internal fun ActivityConversation.transcriptAnchor(): TranscriptAnchors.Anchor? {
    with(this@transcriptAnchor.owner) {
        with(this@transcriptAnchor) {
            return capture(messages, scroll)

        }
    }
}
