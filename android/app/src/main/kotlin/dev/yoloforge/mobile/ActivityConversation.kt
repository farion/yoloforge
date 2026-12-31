package dev.yoloforge.mobile

import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.MainActivity.SessionControls
import dev.yoloforge.mobile.OpenCodeQuestion.Reply
import dev.yoloforge.mobile.ProjectAutomation.TimelineEntry
import org.json.JSONArray
import org.json.JSONObject

internal class ActivityConversation(
    internal val owner: MainActivity,
    internal var selected: String?,
    internal val directId: String?,
    internal val back: (() -> Unit)?,
    internal val transcript: LinearLayout,
    internal var follow: Boolean,
) {
    internal var unifiedHistory: IntentHistoryState? = null
    internal val reads = ConversationReadScope(owner)

    internal val interruptEscape = DoubleEscape()

    internal val messages: LinearLayout = owner.column()

    internal lateinit var questions: LinearLayout

    internal lateinit var extra: LinearLayout

    internal val emptyArchive =
        CollectionContent(owner).apply {
            val text = "Für diesen Lauf ist kein OpenCode-Verlauf gespeichert."
            show(listOf(text)) { CollectionMessage(text) }
        }

    internal var integrator = false

    internal var intentPane = IntentPane.SESSION

    internal var intentPayload: JSONObject? = null

    internal var intentSettings: JSONObject? = null

    internal var intentMcpChoices: JSONArray? = null

    internal var intentSettingsUnavailable = false

    internal var intentReadError = ""

    internal var passiveRenderKey = ""

    internal val integrationLog: MutableMap<Long?, JSONObject> = HashMap<Long?, JSONObject>()

    internal var integrationBefore: Long = 0

    internal var integrationLogReadAt: Long = 0

    internal var integrationLogVersion: Long = 0

    internal var intentMerger: ActivityMergerTimeline? = null

    internal val activityRow = ConversationActivityView(owner)

    internal val subagents: LinearLayout = owner.column()

    internal var subagentCommand: String? = ""
    internal var navigation = SessionFamilyNavigation()
    internal val childPages = HashMap<String, JSONObject>()
    internal var navigationMainRoute: String? = null
    internal var childRead = false
    internal var childError: String? = null
    internal var familyPageRead = false
    internal var shellDialog: NativeShellDialog? = null
    internal var shellRead = false
    internal var shellRefreshPending = false

    internal val viewport = owner.pageBody as ConversationViewport

    internal val scroll = viewport.scroll

    internal val olderLink = ConversationActionView(owner, link = true)

    internal var history = ConversationArchiveReader(readPrompts = true)

    internal val questionDetails = ConversationQuestions()

    internal var displayedQuestions: List<JSONObject>? = mutableListOf<JSONObject>()

    internal var questionReadFailed = false

    internal val poll = Runnable { request(false) }

    internal val questionDrafts: MutableList<() -> Unit> = ArrayList<() -> Unit>()

    internal val clarificationDrafts: MutableList<() -> Unit> = ArrayList<() -> Unit>()

    internal var info: LinearLayout? = null

    internal var directOptions: LinearLayout? = null

    internal var phaseStrip: PhaseSelectorView? = null

    internal var directTrash: NavigationActionView? = null

    internal var directArchive: NavigationActionView? = null

    internal var initialOptions: DirectOptions? = null

    internal var initialOptionsView: ChatStartOptionsView? = null

    internal var initialModel = 0
    internal var initialReasoning: JSONObject = ReasoningOptions.inherit()

    internal val initialMcps: MutableSet<String> = LinkedHashSet<String>()

    internal var titleStatus: PhaseStatusState? = null

    internal var run: JSONObject? = null

    internal var ticket: JSONObject? = null

    internal var direct: JSONObject? = null

    internal var controls: SessionControls? = null

    internal var reopeningRevision: Long = 0

    internal var reopeningImplementation = false

    internal var reopeningPrompt: JSONObject? = null

    internal var editor: SessionEditor? = null

    internal var extraAction: ConversationActionView? = null

    internal var decisionCloseAction: ConversationActionView? = null
    internal var handoffLink: ConversationActionView? = null

    internal var infoKey: String? = null

    internal var phaseKey: String? = null

    internal var questionKey: String? = null

    internal var provisionalKey: String? = null

    internal var renderedQuestions: String? = null

    internal val replyControls: LinearLayout = owner.conversationControls()

    internal var conversationKey: String? = null

    internal var savedViewport: ChatViewportState? = null

    internal var viewportRestored = false

    internal var viewportRestoreScheduled = false

    internal val submittedAnswers: MutableMap<String, JSONObject> = HashMap<String, JSONObject>()

    internal var toolQuestions: MutableList<OpenCodeQuestion> = mutableListOf<OpenCodeQuestion>()

    internal var reply: Reply? = null

    internal var showNormalEditor = false

    internal var factoryNotice: CollectionContent? = null

    internal var normalEditorBlocker: String? = null

    internal var renderedEmpty = false

    internal var automation = mutableListOf<TimelineEntry>()

    internal var automationKey = ""

    internal var renderedAutomation = ""

    internal var renderedMessages: List<ConversationHistory.Message> =
        with(owner) {
            with(this@ActivityConversation) { mutableListOf<ConversationHistory.Message>() }
        }

    internal var displayedPrompts: Map<String, TranscriptPrompt.Metadata> =
        with(owner) {
            with(this@ActivityConversation) { mapOf<String, TranscriptPrompt.Metadata>() }
        }

    internal var renderedPrompts: Map<String, TranscriptPrompt.Metadata> =
        with(owner) {
            with(this@ActivityConversation) { mapOf<String, TranscriptPrompt.Metadata>() }
        }

    internal var inFlight = false

    internal var forceNext = false

    internal var snapshotNext = false

    internal var failed = false

    internal var implementationRevision: Long = -1

    internal var loadingOlder = false

    internal var olderRequested = false

    internal var hasOlder = false

    internal var initialHistory = true

    internal var loadingIntentContext = false

    internal var confirmedEmpty = false

    internal var historyReady = false

    internal var snapshotReadAt: Long = 0

    internal var lastMessages: List<ConversationHistory.Message> =
        with(owner) {
            with(this@ActivityConversation) { mutableListOf<ConversationHistory.Message>() }
        }

    internal val expandedTranscriptBlocks: MutableSet<String> = HashSet<String>()

    internal var directPromptInsteadOfAnswer = false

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
                surface.addView(
                    activityRow,
                    surface.indexOfChild(pageBody) + 1,
                    LinearLayout.LayoutParams(-1, -2),
                )
                surface.addView(
                    subagents,
                    surface.indexOfChild(pageBody) + 1,
                    LinearLayout.LayoutParams(-1, -2),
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
                            if (
                                currentReply(version) && index >= 0 && index <= reply!!.choices.size
                            )
                                selectReplyTab(index)
                        }

                        override fun selectOption(version: String, value: String, custom: Boolean) {
                            if (!currentReply(version) || replyLocked() || reply!!.active() == null)
                                return
                            if (editor != null) editor!!.flushEdit()
                            val choice = reply!!.active()
                            if (custom)
                                choice!!.own =
                                    !OpenCodeQuestion.multiple(choice.schema) || !choice.own
                            else choice!!.select(value)
                            updateReplyTabs()
                            updateReplyComposer()
                            saveReplyDraft()
                        }
                    },
                )
            }
        }
    }
}
