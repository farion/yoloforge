package dev.yoloforge.mobile

import androidx.core.view.isVisible

import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import dev.yoloforge.mobile.ModelLabels.label
import java.util.function.Function
import java.util.function.ToLongFunction
import kotlin.math.max

internal fun ActivityConversation.updateDirect(flow: IntentFlow) {
    with(this@updateDirect.owner) {
        with(this@updateDirect) {
            val title = flow.directTitle(direct!!)
            screenHeading.show(title)
            val open = IntentFlow.directOpen(direct)
            val preparationFailed = open && direct!!.optBoolean("preparation_failed")
            if (preparationFailed && (info == null || info!!.getVisibility() != View.VISIBLE)) {
                if (info == null) {
                    info = column()
                    info!!.setPadding(dp(14), dp(14), dp(14), dp(8))
                    page!!.addView(info, 0)
                    val hint = if (flow.directPromptQueue(direct))
                        "Die Vorbereitung ist fehlgeschlagen. Ein neuer Prompt stößt die Vorbereitung erneut an. Eingereihte Prompts bleiben erhalten."
                    else "Die Vorbereitung ist fehlgeschlagen. Sende den Prompt erneut, um sie zu wiederholen."
                    collectionContent(info!!, listOf(hint)) { IntentLiteralScreen(hint, FactoryStyle.MUTED) }
                }
                info!!.setVisibility(View.VISIBLE)
            } else if (!preparationFailed && info != null) info!!.setVisibility(View.GONE)
            val path = "/v1/directs/" + directId + "/prompt"
            val root = IntentFlow.root(run)
            val directQueue = flow.directPromptQueue(direct)
            val queued =
                (!directQueue || flow.supports("session-prompt-delivery-v1")) && flow.nativePromptQueue(
                    run
                )
            val pinned = !direct!!.isNull("selection")
            directTrash?.blocked = directActionBlocker(flow, "direct-delete-v1")
            if (directArchive != null) {
                directArchive!!.setVisibility(if (open) View.VISIBLE else View.GONE)
                directArchive!!.blocked = directActionBlocker(flow, "direct-archive-v1")
            }
            if (directOptions != null) directOptions!!.setVisibility(if (open && !pinned) View.VISIBLE else View.GONE)
            if (pinned && editor != null) editor!!.selection = null
            if (pinned || editor != null) updateEditor(
                path, if (open) (if (queued) queuedPromptPath(root) else path) else null,
                if (!online)
                    "Keine Verbindung zur Factory."
                else
                    if (!directQueue && flow.promptQuestionBlocker(run) != null)
                        flow.promptQuestionBlocker(run)
                    else
                        if (!directQueue && !queued && IntentFlow.live(run)) "In dieser Session läuft noch ein Auftrag." else null
            )

        }
    }
}

internal fun ActivityConversation.directActionBlocker(
    flow: IntentFlow,
    capability: String?
): String? {
    with(this@directActionBlocker.owner) {
        with(this@directActionBlocker) {
            if (!online) return "Keine Verbindung zur Factory."
            if (!flow.supports(capability)) return "Factory aktualisieren."
            val pending = sessionWriteBlocker()
            if (pending != null) return pending
            // The server checks live work transactionally. A scoped response
            // can omit the command; that must not permanently disable deletion.
            return null

        }
    }
}

internal fun ActivityConversation.updateFactoryNotice(agent: String) {
    with(this@updateFactoryNotice.owner) {
        with(this@updateFactoryNotice) {
            if (factoryNotice != null && agent != factoryNotice!!.getTag()) {
                extra.removeView(factoryNotice)
                factoryNotice = null
            }
            if (factoryNotice == null && !agent.isEmpty()) {
                factoryNotice = factoryAgentNotice(agent)
                factoryNotice!!.setTag(agent)
                addControl(extra, factoryNotice, true)
            }

        }
    }
}

internal fun ActivityConversation.updateEditor(
    draftPath: String?,
    path: String?,
    blocked: String?
) {
    with(this@updateEditor.owner) {
        with(this@updateEditor) {
            showNormalEditor = path != null
            normalEditorBlocker = blocked
            if (showNormalEditor && editor != null && (editor!!.draftPath != draftPath)) {
                editor!!.persist.run()
                inlineDrafts.remove(editor!!.persist)
                surface!!.removeView(editor!!.container)
                editor = null
            }
            if (showNormalEditor && editor == null) editor =
                sessionComposer(requireNotNull(draftPath), path, null, blocked)
            if (editor == null) return
            editor!!.path = path
            editor!!.intentSession = ticket != null
            editor!!.intentImplementation = ticket != null && run != null && !IntentFlow.discussion(run)
            if (editor!!.answerAction == null) showNormalPrompt()

        }
    }
}

/** Transport completion changes availability even when no session event follows. */
internal fun ActivityConversation.refreshPromptAvailability() {
    if (editor == null) return
    when {
        unifiedHistory != null -> updateUnifiedComposer()
        editor!!.answerAction != null -> updateReplyAction()
        else -> showNormalPrompt()
    }
}

internal fun ActivityConversation.showNormalPrompt() {
    with(this@showNormalPrompt.owner) {
        with(this@showNormalPrompt) {
            editor!!.container.setVisibility(if (showNormalEditor) View.VISIBLE else View.GONE)
            editor!!.action(
                "Prompt senden",
                if (normalEditorBlocker == null) sessionWriteBlocker() else normalEditorBlocker,
                false
            )

        }
    }
}

internal fun ActivityConversation.updateActivityFooter(): Boolean {
    with(this@updateActivityFooter.owner) {
        with(this@updateActivityFooter) {
            val composing = editor != null && editor!!.container.isVisible
            val parent = if (composing) editor!!.footer else surface
            if (activityRow.getParent() !== parent) {
                (activityRow.getParent() as ViewGroup).removeView(activityRow)
                if (composing) parent!!.addView(
                    activityRow,
                    0,
                    LinearLayout.LayoutParams(0, -2, 1f)
                )
                else surface!!.addView(
                    activityRow,
                    surface!!.indexOfChild(pageBody) + 1,
                    LinearLayout.LayoutParams(-1, -2)
                )
            }
            return composing

        }
    }
}

internal fun ActivityConversation.extraAction(title: String?, blocked: String?, action: Runnable) {
    with(this@extraAction.owner) {
        with(this@extraAction) {
            if (extraAction == null) {
                extraAction = ConversationActionView(owner)
                addControl(extra, extraAction, false)
            }
            extraAction!!.setVisibility(View.VISIBLE)
            extraAction!!.show(title.orEmpty(), blocked, action)

        }
    }
}

internal fun ActivityConversation.followUpBrief(): String? {
    with(this@followUpBrief.owner) {
        with(this@followUpBrief) {
            return lastMessages.stream().filter { row ->
                val action = DirectAction.Companion.fromMessage(row.value())
                action != null && action.kind() == DirectAction.Kind.FOLLOW_UP
            }.max(
                Comparator.comparingLong<ConversationHistory.Message>(ToLongFunction { it.capturedMs() })
                    .thenComparingLong(ToLongFunction { it.sequence() })
            )
                .map<String>(Function { row ->
                    DirectAction.Companion.fromMessage(
                        row.value()
                    )!!.brief()
                }).orElse(null)

        }
    }
}
