package dev.yoloforge.mobile

import android.os.SystemClock
import android.widget.LinearLayout
import dev.yoloforge.mobile.ChatViewportRestore.plan
import dev.yoloforge.mobile.TranscriptAnchors.offset
import dev.yoloforge.mobile.TranscriptAnchors.restore
import org.json.JSONException
import org.json.JSONObject

internal fun ActivityConversation.interruptKey() {
    with(this@interruptKey.owner) {
        with(this@interruptKey) {
            val spec = if (run == null) null else run!!.optJSONObject("agent_spec")
            val progress = if (run == null) null else run!!.optJSONObject("agent_progress")
            val runner =
                if (run == null) null else find("runners", IntentFlow.field(run, "runner_id"))
            val capabilities = if (runner == null) null else runner.optJSONArray("capabilities")
            var supported = false
            if (capabilities != null)
                for (i in 0..<capabilities.length()) if (
                    "session-interrupt-v1" == capabilities.optString(i)
                )
                    supported = true
            if (
                run != null &&
                    "00000000-0000-4000-8000-000000000001" == IntentFlow.field(run, "runner_id") &&
                    intentFlow().supports("session-interrupt-v1")
            )
                supported = true
            if (
                !online ||
                    editor == null ||
                    !editor!!.isShown() ||
                    spec == null ||
                    progress == null ||
                    !supported ||
                    ("accepted" != IntentFlow.field(run, "state")) ||
                    !mutableSetOf<String>("running", "waiting_input")
                        .contains(IntentFlow.field(progress, "phase")) ||
                    !IntentFlow.factoryAgentName(IntentFlow.role(run)).isEmpty()
            ) {
                interruptEscape.reset()
                return
            }
            if (!interruptEscape.press(IntentFlow.field(run, "id"), SystemClock.uptimeMillis())) {
                renderMessages()
                connectionHandler.postDelayed(
                    { if (liveConversation == this) renderMessages() },
                    2000,
                )
                return
            }
            renderMessages()
            try {
                if (vault.get("pending") != null) {
                    deliveryNotice()
                    return
                }
                write(
                    "POST",
                    "/v1/commands/" + IntentFlow.root(run) + "/interrupt",
                    newRequest().put("command_id", IntentFlow.field(run, "id")),
                )
            } catch (failure: Exception) {
                toast("Prompt konnte nicht abgebrochen werden.")
            }
        }
    }
}

internal fun ActivityConversation.reopeningBlocker(): String? {
    with(this@reopeningBlocker.owner) {
        with(this@reopeningBlocker) {
            return if (reopeningImplementation)
                IntentFlow.implementationFollowupStatus(ticket, reopeningRevision)
            else "Warte, bis die Diskussion gestartet ist."
        }
    }
}

internal fun ActivityConversation.followIntentScope(id: String?, selectedRun: JSONObject?) {
    with(this@followIntentScope.owner) {
        with(this@followIntentScope) {
            val root = IntentFlow.root(selectedRun)
            try {
                viewQuery = intentSessionQuery(id, if (root.isEmpty()) null else root)
                viewKey = ""
            } catch (failure: JSONException) {
                throw IllegalStateException(failure)
            }
        }
    }
}

internal fun ActivityConversation.currentReply(version: String): Boolean {
    with(this@currentReply.owner) {
        with(this@currentReply) {
            return liveConversation == this &&
                reply != null &&
                version == reply!!.question.version()
        }
    }
}

internal fun ActivityConversation.bindState() {
    with(this@bindState.owner) {
        with(this@bindState) {
            conversationKey =
                activeApiBase +
                    "/" +
                    (if (unifiedHistory != null) "intent-history/" + openTicket
                    else if (directId != null) "direct/" + directId
                    else
                        "intent/" +
                            openTicket +
                            "/" +
                            selected +
                            "/" +
                            intentPane +
                            "/" +
                            integrator)
            savedViewport = conversationModel.activate(requireNotNull(conversationKey))
            if (unifiedHistory != null) {
                unifiedHistory = conversationModel.intentHistory(requireNotNull(conversationKey))
            } else {
                history = conversationModel.history(requireNotNull(conversationKey))
            }
            expandedTranscriptBlocks.addAll(savedViewport!!.expanded)
            if (!savedViewport!!.following) scroll.pauseFollowing()
        }
    }
}

internal fun ActivityConversation.saveUiState() {
    with(this@saveUiState.owner) {
        with(this@saveUiState) {
            saveReplyDraft()
            rememberViewport()
        }
    }
}

internal fun ActivityConversation.rememberViewport() {
    with(this@rememberViewport.owner) {
        with(this@rememberViewport) {
            if (
                conversationKey == null ||
                    !historyReady ||
                    savedViewport != null && !savedViewport!!.following && !viewportRestored
            )
                return
            val anchor = transcriptAnchor()
            conversationModel.remember(
                conversationKey!!,
                ChatViewportState(
                    anchor?.key as? String,
                    if (anchor == null) 0 else anchor.y,
                    scroll.following,
                    scroll.getScrollY(),
                    expandedTranscriptBlocks,
                ),
            )
        }
    }
}

internal fun ActivityConversation.restoreSavedViewport(): Boolean {
    with(this@restoreSavedViewport.owner) {
        with(this@restoreSavedViewport) {
            if (savedViewport == null || savedViewport!!.following || viewportRestored) {
                viewportRestored = true
                return false
            }
            if (viewportRestoreScheduled) return true
            val keys = scroll.keys()
            val plan = plan(savedViewport!!, keys, hasOlder)
            when (plan.action) {
                ChatViewportRestore.Action.FOLLOW -> viewportRestored = true
                ChatViewportRestore.Action.OLDER -> {
                    if (!loadingOlder) loadOlder()
                }

                ChatViewportRestore.Action.ANCHOR -> {
                    viewportRestoreScheduled = true
                    scroll.pauseFollowing()
                    scroll.restore(
                        TranscriptAnchors.Anchor(requireNotNull(plan.key), plan.offset),
                        { liveConversation == this },
                        { applied ->
                            viewportRestoreScheduled = false
                            viewportRestored = applied
                        },
                    )
                }

                ChatViewportRestore.Action.OFFSET -> {
                    viewportRestoreScheduled = true
                    scroll.pauseFollowing()
                    scroll.post {
                        if (liveConversation == this) {
                            scroll.scrollBy(0, plan.offset)
                            viewportRestoreScheduled = false
                            viewportRestored = true
                        }
                    }
                }
            }
            return true
        }
    }
}

internal fun ActivityConversation.startOptions(): LinearLayout {
    with(this@startOptions.owner) {
        with(this@startOptions) {
            if (directOptions != null) viewport.startPanel.removeView(directOptions)
            directOptions = column()
            directOptions!!.setPadding(dp(16), dp(8), dp(16), 0)
            viewport.startPanel.addView(directOptions, LinearLayout.LayoutParams(-1, -2))
            return directOptions!!
        }
    }
}

internal fun ActivityConversation.stop() {
    with(this@stop.owner) { with(this@stop) { connectionHandler.removeCallbacks(poll) } }
}

internal fun ActivityConversation.close() {
    with(this@close.owner) {
        with(this@close) {
            stop()
            reads.close()
            unifiedHistory?.cancelDocument()
            saveUiState()
            conversationModel.release(history, unifiedHistory)
            // Detached screens can outlive navigation (IME, transitions, pending callbacks).
            // Drop both the view factories and their backing snapshot at the route boundary.
            scroll.release()
            messages.release()
            childPages.clear()
            renderedMessages = emptyList()
            lastMessages = emptyList()
            unifiedHistory = null
            history = ConversationArchiveReader(readPrompts = true)
        }
    }
}

internal fun ActivityConversation.requestSnapshot() {
    with(this@requestSnapshot.owner) {
        with(this@requestSnapshot) {
            snapshotNext = true
            request(false)
        }
    }
}
