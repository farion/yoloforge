package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.core.view.isVisible
import org.json.JSONArray
import org.json.JSONObject

internal fun ActivityConversation.presentNavigation() {
    val state = navigation
    if (state.root.isBlank()) return
    val select: (String?) -> Unit = { selectSubsession(it) }
    val shell: (String) -> Unit = { openNativeShell(it) }
    val more: () -> Unit = { readNavigationPage() }
    val composer = editor
    if (composer != null && composer.container.isVisible) {
        composer.navigation(state, select, shell, more)
        subagents.visibility = View.GONE
    } else {
        subagents.visibility = View.VISIBLE
        subagents.removeAllViews()
        subagents.addView(
            ComposeView(owner).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent { YoloTheme { SessionNavigationContent(state, select, shell, more) } }
            },
            LinearLayout.LayoutParams(-1, -2),
        )
    }
}

internal fun ActivityConversation.readNavigationPage(firstRoot: String? = null) {
    val suffix = if (firstRoot != null) "" else "?after=${navigation.next ?: return}"
    if (firstRoot != null) subagentCommand = firstRoot
    if (familyPageRead || !owner.online) return
    familyPageRead = true
    val root = firstRoot ?: navigation.root
    reads.navigation {
        var error: Exception? = null
        val page =
            try {
                owner.api().optionalObject("/v1/commands/$root/subagents$suffix")
            } catch (failure: Exception) {
                error = failure
                null
            }
        owner.ui {
            familyPageRead = false
            if (owner.liveConversation !== this@readNavigationPage || !owner.foreground) return@ui
            if (subagentCommand != root) {
                subagentCommand?.takeIf { it.isNotBlank() }?.let { readNavigationPage(it) }
                return@ui
            }
            if (error != null) {
                owner.reportReadFailure(error, "Subsessions konnten nicht geladen werden.")
                return@ui
            }
            if (firstRoot != null) showSubagents(root, page)
            else if (navigation.root == root && page != null) {
                navigation = navigation.merge(root, page)
                presentNavigation()
                readNavigationPage()
            }
        }
    }
}

internal fun ActivityConversation.selectSubsession(id: String?) {
    val selectedNavigation = navigation.select(id)
    if (selectedNavigation === navigation) return
    editor?.flushEdit()
    saveReplyDraft()
    val mainRoute = navigationMainRoute ?: conversationKey ?: "native-family/${navigation.root}"
    navigationMainRoute = mainRoute
    val anchor = scroll.capture()
    owner.conversationModel.remember(
        conversationKey ?: mainRoute,
        ChatViewportState(
            anchor?.key as? String,
            anchor?.y ?: 0,
            scroll.following,
            scroll.scrollY,
            expandedTranscriptBlocks,
        ),
    )
    navigation = selectedNavigation
    conversationKey = if (id == null) mainRoute else "$mainRoute/subsession/$id"
    val remembered = owner.conversationModel.activate(requireNotNull(conversationKey))
    savedViewport = remembered
    viewportRestored = true
    scroll.pauseFollowing()
    if (id == null) {
        editor?.leaveAnswerMode()
        val flow = IntentFlow(owner.snapshot)
        update(flow, run, ticket, direct)
        renderedMessages = emptyList()
        renderMessages()
    } else {
        updateSubsessionComposer()
        renderSubsession()
        readSelectedSubsession()
    }
    presentNavigation()
    val selected = id ?: "main"
    scroll.post {
        if ((navigation.selected ?: "main") == selected) {
            val savedAnchor = remembered.anchor
            if (remembered.following) scroll.jumpToEnd()
            else if (savedAnchor != null)
                scroll.restore(
                    TranscriptAnchors.Anchor(savedAnchor, remembered.offset),
                    { (navigation.selected ?: "main") == selected },
                    {},
                )
            else scroll.scrollBy(0, remembered.scrollY)
        }
    }
}

internal fun ActivityConversation.updateSubsessionComposer() {
    if (navigation.selected == null) return
    if (editor == null) {
        val path =
            if (unifiedHistory != null) "/v1/tasks/${ticket?.optString("id")}/inputs"
            else "/v1/commands/${navigation.root}/manual-prompt"
        editor =
            owner.sessionComposer(
                path,
                path,
                null,
                "Subsessions können nur auf native Rückfragen antworten.",
            )
    }
    showNormalEditor = true
    editor?.container?.visibility = View.VISIBLE
    presentNavigation()
    val flow = IntentFlow(owner.snapshot)
    val questions =
        resolvedQuestions(flow)
            .filter {
                navigation.acceptsQuestion(it) &&
                    (OpenCodeQuestion.isOpen(it) || IntentFlow.answerQueued(it))
            }
            .toMutableList()
    updateQuestionTool(flow, questions)
    updateInlineQuestions(questions.filter { OpenCodeQuestion.from(it) == null })
    if (reply == null)
        editor?.action("Senden", "Subsessions können nur auf native Rückfragen antworten.", false)
    val child = navigation.selectedChild
    val status = child?.status ?: NativeChildStatus.Archived
    activityRow.show(
        ConversationActivityState(
            status.label,
            status.color,
            child?.title.orEmpty(),
            true,
            true,
            child?.working == true,
        )
    )
    updateActivityFooter()
}

internal fun ActivityConversation.readSelectedSubsession() {
    val selected = navigation.selected ?: return
    if (childRead || !owner.online) return
    childRead = true
    childError = null
    val root = navigation.root
    val previous = childPages[selected]
    reads.submit {
        try {
            val page = owner.api().readSubsessionHistory(root, selected, previous)
            owner.ui {
                childRead = false
                if (
                    owner.liveConversation !== this@readSelectedSubsession ||
                        navigation.root != root
                )
                    return@ui
                childPages[selected] = page
                if (navigation.selected == selected) renderSubsession()
                else if (navigation.selected != null) readSelectedSubsession()
            }
        } catch (failure: Exception) {
            owner.ui {
                childRead = false
                if (owner.liveConversation === this@readSelectedSubsession) {
                    childError = failure.message ?: "Subsession konnte nicht geladen werden."
                    if (navigation.selected == selected) renderSubsession()
                    owner.reportReadFailure(failure, "Subsession konnte nicht geladen werden.")
                }
            }
        }
    }
}

internal fun Api.readSubsessionHistory(
    root: String,
    selected: String,
    previous: JSONObject?,
): JSONObject {
    val path = "/v1/commands/$root/subagents/$selected"
    var page = request("GET", path, null)
    val seen = HashSet<Long>()
    val previousSequences =
        previous
            ?.let { old ->
                IntentFlow.records(old.optJSONArray("entries")).mapTo(HashSet()) {
                    it.getLong("sequence")
                }
            }
            .orEmpty()
    while (true) {
        val before = page.optLong("next_before")
        if (before == 0L || before in previousSequences)
            return mergeChildPage(previous, page, false)
        ConversationArchiveTransport.checkCancelled()
        check(before > 0 && seen.add(before)) { "Subsession cursor did not advance" }
        page = mergeChildPage(page, request("GET", "$path?before=$before", null), true)
    }
}

internal fun mergeChildPage(old: JSONObject?, page: JSONObject, older: Boolean): JSONObject {
    if (old == null) return page
    val oldRows = IntentFlow.records(old.optJSONArray("entries"))
    val newRows = IntentFlow.records(page.optJSONArray("entries"))
    val oldPositions =
        oldRows.associate { row ->
            row.getJSONObject("message").optString("id") to
                (old.optJSONObject("positions")
                    ?.optLong(row.optLong("sequence").toString(), row.optLong("sequence"))
                    ?: row.optLong("sequence"))
        }
    fun batch(window: JSONObject, rows: List<JSONObject>) =
        rows.map { row ->
            val sequence = row.optLong("sequence")
            val message = row.getJSONObject("message")
            val position =
                window
                    .optJSONObject("positions")
                    ?.optLong(
                        sequence.toString(),
                        oldPositions[message.optString("id")] ?: sequence,
                    ) ?: oldPositions[message.optString("id")] ?: sequence
            ConversationHistory.Message(
                "child",
                message,
                sequence,
                position,
                row.optLong("captured_unix_ms"),
                window.optLong("latest_sequence"),
            )
        }
    val ordered = ConversationHistory.ordered(listOf(batch(old, oldRows), batch(page, newRows)))
    val envelopes = (oldRows + newRows).associateBy { it.optLong("sequence") }
    val positions = JSONObject()
    val rows =
        ordered.map { row ->
            positions.put(row.sequence.toString(), row.position)
            envelopes.getValue(row.sequence)
        }
    return page.shallowCopy().put("entries", JSONArray(rows)).put("positions", positions).also {
        if (!older) it.put("next_before", old.opt("next_before"))
        val files =
            (IntentFlow.records(old.optJSONArray("files")) +
                    IntentFlow.records(page.optJSONArray("files")))
                .distinctBy {
                    it.optJSONObject("file")?.optString("message_id") +
                        "/" +
                        it.optJSONObject("file")?.optString("uri")
                }
        it.put("files", JSONArray(files))
    }
}

internal fun ActivityConversation.renderSubsession(): Boolean {
    val selected = navigation.selected ?: return false
    val anchor = scroll.capture()
    messages.begin()
    olderLink.visibility = View.GONE
    val child = navigation.selectedChild
    val status = child?.status ?: NativeChildStatus.Archived
    messages.addView(
        TranscriptPanelView.plain(
            owner,
            "${child?.title ?: "Subagent"} · ${status.label}",
            status.color,
            true,
        )
    )
    child?.started?.let {
        messages.addView(
            TranscriptPanelView.plain(
                owner,
                "Start: ${IntentHistoryProjection.time(it)}",
                FactoryStyle.MUTED,
                true,
            )
        )
    }
    child?.ended?.let {
        messages.addView(
            TranscriptPanelView.plain(
                owner,
                "Ende: ${IntentHistoryProjection.time(it)}",
                FactoryStyle.MUTED,
                true,
            )
        )
    }
    val page = childPages[selected]
    if (page == null) {
        val error = childError ?: if (!owner.online) "Keine Verbindung zur Factory." else null
        messages.addView(
            TranscriptPanelView.plain(
                owner,
                error ?: "Subsession-Verlauf wird geladen …",
                if (error == null) FactoryStyle.MUTED else FactoryStyle.RED,
                true,
            )
        )
        if (error != null) {
            val retry = ConversationActionView(owner)
            retry.show(
                "Erneut versuchen",
                if (owner.online) null else error,
                action = { readSelectedSubsession() },
            )
            messages.addView(retry)
        }
        scroll.publish(messages)
        return true
    }
    val renderer =
        OpenCodeTranscript(
            messages,
            null,
            expandedTranscriptBlocks,
            { owner.previewArchiveImage(it) },
            false,
            owner.toolLinks(navigation.root),
            owner.fileLinks(navigation.root),
            owner.snapshot?.optJSONArray("_model_accesses"),
        )
    for (entry in IntentFlow.records(page.optJSONArray("entries"))) {
        val message = entry.optJSONObject("message") ?: continue
        renderer.append(message, message.optString("id"))
    }
    renderQuestions(
        renderer,
        resolvedQuestions(IntentFlow(owner.snapshot))
            .filter { navigation.acceptsQuestion(it) }
            .mapNotNull { OpenCodeQuestion.from(it) },
    )
    renderer.finish(false)
    for (asset in IntentFlow.records(page.optJSONArray("files"))) {
        val file = asset.optJSONObject("file") ?: continue
        val descriptor =
            JSONObject()
                .put("status", "stored_blob")
                .put("subagent_asset", true)
                .put("command_id", asset.optString("root_command_id"))
                .put("name", file.optString("name"))
                .put("blob", file)
        messages.defer("child-file/${file.optString("message_id")}", file) {
            owner.column().apply {
                val save = ConversationActionView(owner, link = true)
                save.show(
                    "Anhang speichern: ${file.optString("name")}",
                    null,
                    action = { owner.chooseArchiveFile(descriptor) },
                )
                addView(save)
                if (MainActivity.previewableImage(file)) owner.archiveThumbnail(this, descriptor)
            }
        }
    }
    scroll.publish(messages)
    if (anchor != null) scroll.restore(anchor, { navigation.selected == selected }, {})
    return true
}

internal fun ActivityConversation.openNativeShell(id: String) {
    val shell = navigation.shells.firstOrNull { it.id == id } ?: return
    shellDialog?.dismiss()
    val dialog = NativeShellDialog(owner, shell)
    shellDialog = dialog
    dialog.setOnDismissListener { if (shellDialog === dialog) shellDialog = null }
    dialog.show()
    refreshNativeShell()
}

internal fun ActivityConversation.refreshNativeShell() {
    val dialog = shellDialog ?: return
    if (shellRead) {
        shellRefreshPending = true
        return
    }
    if (!owner.online) {
        dialog.failed("Keine Verbindung zur Factory.")
        return
    }
    shellRead = true
    val root = navigation.root
    reads.submit {
        try {
            val result =
                owner.api().request("GET", "/v1/commands/$root/shells/${dialog.shellId}", null)
            owner.ui {
                shellRead = false
                if (shellDialog === dialog) dialog.refresh(result.toNativeShell())
                if (shellRefreshPending || shellDialog != null && shellDialog !== dialog) {
                    shellRefreshPending = false
                    refreshNativeShell()
                }
            }
        } catch (failure: Exception) {
            owner.ui {
                shellRead = false
                if (shellDialog === dialog) {
                    dialog.failed(failure.message ?: "Shell-Ausgabe konnte nicht geladen werden.")
                    owner.connectionHandler.postDelayed(
                        {
                            if (
                                owner.liveConversation === this@refreshNativeShell &&
                                    shellDialog === dialog
                            )
                                refreshNativeShell()
                        },
                        8000,
                    )
                } else if (shellDialog != null) refreshNativeShell()
            }
        }
    }
}
