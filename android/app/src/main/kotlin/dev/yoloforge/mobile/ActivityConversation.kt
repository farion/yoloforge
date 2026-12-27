package dev.yoloforge.mobile

import android.graphics.Typeface
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import dev.yoloforge.mobile.DirectOptions
import dev.yoloforge.mobile.MainActivity.SessionControls
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeQuestion.Reply
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.ProjectAutomation.TimelineEntry
import org.json.JSONArray
import org.json.JSONObject

internal class ActivityConversation(
    internal val owner: MainActivity,
    internal var selected: String?,
    internal val directId: String?,
    internal val back: Runnable?,
    internal val transcript: LinearLayout,
    internal var follow: Boolean
) {
    internal var unifiedHistory: IntentHistoryState? = null
    internal val reads =
        with(owner) { with(this@ActivityConversation) { ConversationReadScope(owner) } }

    internal val interruptEscape =
        with(owner) { with(this@ActivityConversation) { DoubleEscape() } }

    internal val messages: LinearLayout =
        with(owner) { with(this@ActivityConversation) { column() } }

    internal lateinit var questions: LinearLayout

    internal lateinit var extra: LinearLayout

    internal val emptyArchive = CollectionContent(owner).apply {
        val text = "Für diesen Lauf ist kein OpenCode-Verlauf gespeichert."
        show(listOf(text)) { CollectionMessage(text) }
    }

    internal var integrator = with(owner) { with(this@ActivityConversation) { false } }

    internal var intentPane = with(owner) { with(this@ActivityConversation) { IntentPane.SESSION } }

    internal var intentPayload: JSONObject? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var intentSettings: JSONObject? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var intentMcpChoices: JSONArray? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var intentSettingsUnavailable =
        with(owner) { with(this@ActivityConversation) { false } }

    internal var intentReadError = with(owner) { with(this@ActivityConversation) { "" } }

    internal var passiveRenderKey = with(owner) { with(this@ActivityConversation) { "" } }

    internal val integrationLog: MutableMap<Long?, JSONObject> =
        with(owner) { with(this@ActivityConversation) { HashMap<Long?, JSONObject>() } }

    internal var integrationBefore: Long = with(owner) { with(this@ActivityConversation) { 0 } }

    internal var integrationLogReadAt: Long = with(owner) { with(this@ActivityConversation) { 0 } }

    internal var integrationLogVersion: Long = with(owner) { with(this@ActivityConversation) { 0 } }

    internal var intentMerger: ActivityMergerTimeline? = null

    internal val activityRow =
        with(owner) { with(this@ActivityConversation) { ConversationActivityView(owner) } }

    internal val subagents: LinearLayout =
        with(owner) { with(this@ActivityConversation) { column() } }

    internal var subagentCommand: String? = with(owner) { with(this@ActivityConversation) { "" } }
    internal var navigation = SessionFamilyNavigation()
    internal val childPages = HashMap<String, JSONObject>()
    internal var navigationMainRoute: String? = null
    internal var childRead = false
    internal var childError: String? = null
    internal var familyPageRead = false
    internal var shellDialog: NativeShellDialog? = null
    internal var shellRead = false
    internal var shellRefreshPending = false

    internal val viewport =
        with(owner) { with(this@ActivityConversation) { pageBody as ConversationViewport } }

    internal val scroll = with(owner) { with(this@ActivityConversation) { viewport.scroll } }

    internal val olderLink = ConversationActionView(owner, link = true)

    internal var history =
        with(owner) { with(this@ActivityConversation) { ConversationHistory.Reader(true) } }

    internal val questionDetails =
        with(owner) { with(this@ActivityConversation) { ConversationQuestions() } }

    internal var displayedQuestions: List<JSONObject>? =
        with(owner) { with(this@ActivityConversation) { mutableListOf<JSONObject>() } }

    internal var questionReadFailed = with(owner) { with(this@ActivityConversation) { false } }

    internal val poll =
        with(owner) { with(this@ActivityConversation) { Runnable { request(false) } } }

    internal val questionDrafts: MutableList<Runnable> =
        with(owner) { with(this@ActivityConversation) { ArrayList<Runnable>() } }

    internal val clarificationDrafts: MutableList<Runnable> =
        with(owner) { with(this@ActivityConversation) { ArrayList<Runnable>() } }

    internal var info: LinearLayout? = with(owner) { with(this@ActivityConversation) { null } }

    internal var directOptions: LinearLayout? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var phaseStrip: PhaseSelectorView? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var directTrash: NavigationActionView? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var directArchive: NavigationActionView? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var initialOptions: DirectOptions? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var initialOptionsView: ChatStartOptionsView? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var initialModel = with(owner) { with(this@ActivityConversation) { 0 } }

    internal val initialMcps: MutableSet<String> =
        with(owner) { with(this@ActivityConversation) { LinkedHashSet<String>() } }

    internal var titleStatus: PhaseStatusState? = null

    internal var titleAccept: NavigationActionView? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var run: JSONObject? = with(owner) { with(this@ActivityConversation) { null } }

    internal var ticket: JSONObject? = with(owner) { with(this@ActivityConversation) { null } }

    internal var direct: JSONObject? = with(owner) { with(this@ActivityConversation) { null } }

    internal var controls: SessionControls? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var reopeningRevision: Long = with(owner) { with(this@ActivityConversation) { 0 } }

    internal var reopeningImplementation = with(owner) { with(this@ActivityConversation) { false } }

    internal var reopeningPrompt: JSONObject? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var editor: SessionEditor? = with(owner) { with(this@ActivityConversation) { null } }

    internal var extraAction: ConversationActionView? = null

    internal var decisionCloseAction: ConversationActionView? = null
    internal var handoffLink: ConversationActionView? = null

    internal var infoKey: String? = with(owner) { with(this@ActivityConversation) { null } }

    internal var phaseKey: String? = with(owner) { with(this@ActivityConversation) { null } }

    internal var questionKey: String? = with(owner) { with(this@ActivityConversation) { null } }

    internal var provisionalKey: String? = with(owner) { with(this@ActivityConversation) { null } }

    internal var renderedQuestions: String? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal val replyControls: LinearLayout =
        with(owner) { with(this@ActivityConversation) { conversationControls() } }

    internal var conversationKey: String? = with(owner) { with(this@ActivityConversation) { null } }

    internal var savedViewport: ChatViewportState? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var viewportRestored = with(owner) { with(this@ActivityConversation) { false } }

    internal var viewportRestoreScheduled =
        with(owner) { with(this@ActivityConversation) { false } }

    internal val submittedAnswers: MutableMap<String, JSONObject> =
        with(owner) { with(this@ActivityConversation) { HashMap<String, JSONObject>() } }

    internal var toolQuestions: MutableList<OpenCodeQuestion> =
        with(owner) { with(this@ActivityConversation) { mutableListOf<OpenCodeQuestion>() } }

    internal var reply: Reply? = with(owner) { with(this@ActivityConversation) { null } }

    internal var showNormalEditor = with(owner) { with(this@ActivityConversation) { false } }

    internal var factoryNotice: CollectionContent? = null

    internal var normalEditorBlocker: String? =
        with(owner) { with(this@ActivityConversation) { null } }

    internal var renderedEmpty = with(owner) { with(this@ActivityConversation) { false } }

    internal var automation =
        with(owner) { with(this@ActivityConversation) { mutableListOf<TimelineEntry>() } }

    internal var automationKey = with(owner) { with(this@ActivityConversation) { "" } }

    internal var renderedAutomation = with(owner) { with(this@ActivityConversation) { "" } }

    internal var renderedMessages: List<ConversationHistory.Message> =
        with(owner) { with(this@ActivityConversation) { mutableListOf<ConversationHistory.Message>() } }

    internal var displayedPrompts: Map<String, TranscriptPrompt.Metadata> =
        with(owner) { with(this@ActivityConversation) { mapOf<String, TranscriptPrompt.Metadata>() } }

    internal var renderedPrompts: Map<String, TranscriptPrompt.Metadata> =
        with(owner) { with(this@ActivityConversation) { mapOf<String, TranscriptPrompt.Metadata>() } }

    internal var inFlight = with(owner) { with(this@ActivityConversation) { false } }

    internal var forceNext = with(owner) { with(this@ActivityConversation) { false } }

    internal var snapshotNext = with(owner) { with(this@ActivityConversation) { false } }

    internal var failed = with(owner) { with(this@ActivityConversation) { false } }

    internal var implementationRevision: Long =
        with(owner) { with(this@ActivityConversation) { -1 } }

    internal var loadingOlder = with(owner) { with(this@ActivityConversation) { false } }

    internal var olderRequested = with(owner) { with(this@ActivityConversation) { false } }

    internal var hasOlder = with(owner) { with(this@ActivityConversation) { false } }

    internal var initialHistory = with(owner) { with(this@ActivityConversation) { true } }

    internal var loadingIntentContext = with(owner) { with(this@ActivityConversation) { false } }

    internal var confirmedEmpty = with(owner) { with(this@ActivityConversation) { false } }

    internal var historyReady = with(owner) { with(this@ActivityConversation) { false } }

    internal var snapshotReadAt: Long = with(owner) { with(this@ActivityConversation) { 0 } }

    internal var lastMessages: List<ConversationHistory.Message> =
        with(owner) { with(this@ActivityConversation) { mutableListOf<ConversationHistory.Message>() } }

    internal val expandedTranscriptBlocks: MutableSet<String> =
        with(owner) { with(this@ActivityConversation) { HashSet<String>() } }

    internal var directPromptInsteadOfAnswer =
        with(owner) { with(this@ActivityConversation) { false } }

    init {
        with(owner) {
            with(this@ActivityConversation) {
                olderLink.setPaddingRelative(dp(14), 0, dp(14), 0)
                updateOlderLink()
                transcript.addView(olderLink, LinearLayout.LayoutParams(-1, -2))
                transcript.addView(messages)
                emptyArchive.setVisibility(View.GONE)
                transcript.addView(emptyArchive)
                questions = conversationControls()
                extra = conversationControls()
                // Read-only sessions can still show live activity without a composer.
                surface!!.addView(
                    activityRow,
                    surface!!.indexOfChild(pageBody) + 1,
                    LinearLayout.LayoutParams(-1, -2)
                )
                surface!!.addView(
                    subagents,
                    surface!!.indexOfChild(pageBody) + 1,
                    LinearLayout.LayoutParams(-1, -2)
                )
                subagents.setGravity(Gravity.END)
                subagents.setVisibility(View.GONE)
                QuestionReplyContent(
                    replyControls,
                    conversationModel,
                    object : QuestionReplyEvents {
                        override fun togglePrompt(version: String) {
                            if (!currentReply(version)) return
                            saveReplyDraft()
                            directPromptInsteadOfAnswer = !directPromptInsteadOfAnswer
                            renderReplyControls()
                            updateReplyComposer()
                        }

                        override fun selectTab(version: String, index: Int) {
                            if (currentReply(version) && index >= 0 && index <= reply!!.choices.size) selectReplyTab(
                                index
                            )
                        }

                        override fun selectOption(version: String, value: String, custom: Boolean) {
                            if (!currentReply(version) || replyLocked() || reply!!.active() == null) return
                            if (editor != null) editor!!.flushEdit()
                            val choice = reply!!.active()
                            if (custom) choice!!.own =
                                !OpenCodeQuestion.Companion.multiple(choice!!.schema) || !choice!!.own
                            else choice!!.select(value)
                            updateReplyTabs()
                            updateReplyComposer()
                            saveReplyDraft()
                        }
                    })

            }
        }
    }
}
