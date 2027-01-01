package dev.yoloforge.mobile

import android.app.Dialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultCallback
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.lifecycle.ViewModelProvider
import dev.yoloforge.mobile.ActivitySnapshotRefresh.Scheduler
import dev.yoloforge.mobile.AndroidNavigationState.normalize
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.AndroidWindowPolicy.install
import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.Infrastructure.Observations
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.MainActivity.Companion.OVERVIEW_STAGES
import dev.yoloforge.mobile.MainActivity.OverviewTarget
import dev.yoloforge.mobile.MainActivity.ProjectAgent
import dev.yoloforge.mobile.MainActivity.SentSessionPrompt
import dev.yoloforge.mobile.MainActivity.SignInAttempt
import dev.yoloforge.mobile.OpenCodeTranscript.PreviewLine
import dev.yoloforge.mobile.TranscriptAnchors.restore
import java.util.UUID
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    override fun attachBaseContext(newBase: android.content.Context) {
        super.attachBaseContext(LocalAppLanguage.context(newBase))
    }

    internal lateinit var vault: Vault

    internal lateinit var page: LinearLayout

    internal var loading: PageLoadingOverlay? = null

    internal var loadedView: ApiView? = null
    internal val snapshot: JSONObject?
        get() = loadedView?.snapshot

    internal var activeApi: Api? = null

    internal var activeApiBase: String? = null

    internal var activeApiToken: String? = null

    internal var releasesMenuRow: NavigationRowView? = null

    internal var agentsMenuRow: NavigationRowView? = null

    internal var intentsMenuRow: NavigationRowView? = null

    internal var directsMenuRow: NavigationRowView? = null

    internal var releaseMenuRunning = false

    internal var signInAttempt: SignInAttempt? = null

    internal var mergerTimeline: ActivityMergerTimeline? = null

    internal var syncMenuRow: NavigationRowView? = null

    internal val syncStatus = ProjectSyncCache()

    internal var archiveImageDialog: Dialog? = null
    internal val transcriptThumbnails = TranscriptThumbnailCache()

    internal var projectId: String? = null

    internal val images = ArrayList<JSONObject>()

    internal var prompt: IntentComposer? = null

    internal var composeModel: JSONObject? = null
    internal var composeReasoning: JSONObject = ReasoningOptions.inherit()

    internal var composeMcps: JSONArray? = null

    internal var composeOptionsChanged = false

    internal var generation = 0

    internal var composing = false

    internal var composeProjectKnowledge = false

    internal var composeDependencies: List<String>? = null
    internal var dependencyChoices: List<JSONObject> = emptyList()
    internal var composeGrillMe: Boolean? = null

    internal var composeRunner = ""

    internal var editTicket: JSONObject? = null

    internal var editToken: String? = null

    internal var convertingDirect: String? = null
    internal var composeDirectAction: String? = null
    internal var statisticsDialog: StatisticsDialog? = null

    internal var convertingSource: String? = null

    internal var editFiles: JSONArray? = null

    internal val restoration = ActivityRestoration()

    internal var archiveCommand: String? = null

    internal var archiveAfter: Long = 0

    internal var archiveRevision: Long? = null

    internal val promptFiles: MutableList<JSONObject> = ArrayList<JSONObject>()

    internal lateinit var frame: FrameLayout

    internal val hasScreen: Boolean
        get() = ::frame.isInitialized

    internal lateinit var surface: LinearLayout

    internal lateinit var pageBody: View

    internal var syncPage: LinearLayout? = null

    internal var syncPageProject: String? = null

    internal var flyout: FrameLayout? = null

    internal var flyoutClosing = false

    internal lateinit var projectConfiguration: ProjectConfiguration
    internal lateinit var projectValuesModel: ProjectValuesLoader
    internal lateinit var intentDetailsModel: IntentDetailsViewModel

    internal var screenTitle: String? = null

    internal lateinit var screenHeading: HeaderTitleView

    internal lateinit var screenHeader: ActivityHeader

    internal var headerBack: View? = null

    internal var navigationLoad: NavigationLoad? = null

    internal var displayedSection = Section.OVERVIEW

    internal var section = Section.OVERVIEW

    internal val sectionBackground = SectionBackground()

    internal var sessionArchive = false
    internal var chatListShell: ChatListShell? = null
    internal var intentListShell: IntentListShell? = null
    internal var agentsPage: ProjectAgentsPage? = null

    internal var overviewPreview = true
    internal var intentPreview = true
    internal var chatPreview = true

    internal var overviewSession = false

    internal var overviewStage = 0

    internal var overviewScrollY: IntArray? = IntArray(OVERVIEW_STAGES.size)

    internal var overviewExpanded: BooleanArray? = BooleanArray(OVERVIEW_STAGES.size)

    internal var overviewScrolls: Array<ScrollView?>? = null

    internal var overviewMotion: OverviewMotion? = null

    internal val overviewDismissals = OverviewDismissals()

    internal val overviewText = OverviewPreviewCache<List<PreviewLine>?>()

    internal val overviewReading: MutableSet<String> = HashSet<String>()

    internal val overviewTargets: MutableMap<String, MutableList<OverviewTarget>?> =
        HashMap<String, MutableList<OverviewTarget>?>()

    internal lateinit var backNavigation: ActivityBackNavigation

    internal var openTicket: String? = null

    internal var openRun: String? = null

    internal var openDirect: String? = null

    internal var liveConversation: ActivityConversation? = null

    internal var foreground = false

    internal val releaseCache: MutableMap<String, JSONObject> = HashMap<String, JSONObject>()
    internal val releaseUpdates = ReleaseStatusUpdates()

    internal var releaseDetail: String? = null

    internal var releaseOutput: ReleaseOutputDialog? = null

    internal var releaseList: LinearLayout? = null
    internal var releaseListProject: String? = null

    internal var newReleaseButton: NavigationActionView? = null

    internal var releaseOverviewFailed = false

    internal val inlineDrafts: MutableList<() -> Unit> = ArrayList<() -> Unit>()

    internal val draftCheckpoint =
        ActivityDraftCheckpoint(
            object : ActivityDraftCheckpoint.Host {
                override fun saveIntent() {
                    saveDraft()
                }

                override fun inlineDrafts(): MutableList<() -> Unit> {
                    return inlineDrafts
                }

                override fun saveReply() {
                    if (liveConversation != null) liveConversation!!.saveReplyDraft()
                }

                override fun rememberViewport() {
                    if (liveConversation != null) liveConversation!!.rememberViewport()
                }

                override fun failed() {
                    message("Entwurf konnte nicht gespeichert werden")
                }
            }
        )

    internal data class SentSessionPrompt(
        val command: String?,
        val draftKey: String?,
        val body: JSONObject?,
    )

    internal val sentSessionPrompts: MutableMap<String, SentSessionPrompt> =
        LinkedHashMap<String, SentSessionPrompt>() // keyed by OpenCode message ID

    internal val preparingDirectPrompts: MutableMap<String, JSONObject> =
        HashMap<String, JSONObject>() // keyed by Direct ID

    internal var online = false

    internal var connecting = false

    internal var internetRoute = false

    internal val releaseNotices = ReleaseFailureNotices()

    internal var connectionHeader: ConnectionHeaderView? = null

    internal var providerUsageMenuRows: LinearLayout? = null

    internal var providerUsageRows = JSONArray()

    internal var providerUsageError: String? = null

    internal var providerUsagePolled: Long = 0

    internal var connectionView: ConnectionDetailsView? = null

    internal lateinit var connectionModel: ConnectionViewModel

    internal lateinit var conversationModel: ConversationViewModel

    internal var settingsPage: SettingsPage? = null

    internal var infrastructureView: InfrastructureView? = null

    internal val infrastructureObservations = Observations()

    internal var runnerDetailsId: String? = null

    internal var runnerWorkView: CollectionContent? = null

    internal var runnerDetailsStatus: CollectionContent? = null

    internal var displayedRunnerWork: RunnerWork? = null

    @Volatile internal var componentLog = ComponentLog()
    internal var appLogsLoading = false

    internal lateinit var documents: ActivityDocuments

    internal var notificationPermission: ActivityResultLauncher<String>? = null

    internal var logView: ComponentLogView? = null

    internal var logLoading = false

    internal val connectionHandler = Handler(Looper.getMainLooper())

    internal val eventUpdates =
        ActivitySnapshotRefresh(
            object : Scheduler {
                override fun ui(action: () -> Unit) {
                    this@MainActivity.ui(action)
                }

                override fun delayed(action: Runnable, delay: Long) {
                    connectionHandler.postDelayed(action, delay)
                }

                override fun remove(action: Runnable) {
                    connectionHandler.removeCallbacks(action)
                }
            },
            object : ActivitySnapshotRefresh.Host {
                override fun releaseChanged(release: JSONObject) {
                    observeReleaseStatus(release)
                }

                override fun intentChanged(intent: JSONObject) {
                    if (projectId != intent.optString("project_id")) return
                    val id = intent.optString("id")
                    val live = liveConversation
                    val current = live?.ticket?.takeIf { it.optString("id") == id }
                    val known = intentFlow().find("tickets", id) ?: current ?: return
                    if (known.optLong("revision") >= intent.optLong("revision")) return
                    if (IntentState.entries.none { it.code == intent.optString("status") }) return
                    loadedView?.observeIntent(intent)
                    if (live != null) {
                        if (
                            current != null &&
                                current.optLong("revision") < intent.optLong("revision") &&
                                live.unifiedHistory != null &&
                                live.historyReady
                        ) {
                            live.updateUnifiedHistory(intentFlow(), live.run, intent)
                        }
                    } else if (!view().blocked && !view().moving) {
                        when (screenTitle) {
                            "Overview" -> overview()
                            "Intents" -> project()
                        }
                    }
                }

                override fun statisticsChanged(id: String) {
                    statisticsDialog?.changed(id)
                }

                override fun archiveChanged(id: String, archive: JSONObject) {
                    val base = activeApiBase ?: return
                    conversationModel.archiveChanged(base, id, archive)
                    liveConversation?.let { live ->
                        val intent = live.unifiedHistory
                        if (intent != null) {
                            if (live.historyReady && intent.reader.hasSource(id))
                                live.renderMessages()
                        } else if (live.history.hasSource(id)) {
                            live.history.cached()?.let(live::applyHistory)
                        }
                    }
                }

                override fun snapshot(): JSONObject? {
                    return snapshot
                }

                override fun view(): SnapshotRefreshView {
                    return SnapshotRefreshView(
                        foreground,
                        online,
                        liveConversation != null,
                        overviewMotion != null && overviewMotion!!.isRunning(),
                        loading != null ||
                            flyout != null ||
                            composing ||
                            deliveryInFlight ||
                            archiveImageDialog != null ||
                            (!inlineDrafts.isEmpty() && liveConversation == null),
                        screenTitle,
                    )
                }

                override fun api(): Api {
                    return this@MainActivity.api()
                }

                override fun liveSnapshot() {
                    if (liveConversation != null) liveConversation!!.requestSnapshot()
                }

                override fun refresh() {
                    this@MainActivity.refresh(null, true)
                }
            },
        )

    internal var deliveryInFlight = false
    internal val deliveryFeedback = DeliveryFeedback()

    internal var deliveryAuthNotice: String? = null

    internal var nextDeliveryAttempt: Long = 0

    internal var connectionWatch = 0

    internal val connectionProbe = Runnable { this.probeConnection() }

    internal val touchNavigation =
        ActivityTouchNavigation(
            this,
            { frame },
            {
                hasScreen &&
                    loading == null &&
                    flyout == null &&
                    ("Anmeldung" != screenTitle) &&
                    (snapshot != null || "Verbinden" == screenTitle)
            },
            { this.openFlyout() },
            { event -> this.dispatchPlatformTouch(event) },
        )

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        return touchNavigation.dispatch(event)
    }

    internal fun dispatchPlatformTouch(event: MotionEvent?): Boolean {
        return super.dispatchTouchEvent(event)
    }

    public override fun onPause() {
        draftCheckpoint.pause()
        DevicePreferences.navigation(this, snapshot(captureNavigationState()))
        super.onPause()
    }

    public override fun onSaveInstanceState(outState: Bundle) {
        outState.putAll(captureNavigationState())
        super.onSaveInstanceState(outState)
    }

    internal fun captureNavigationState(): Bundle {
        val state = Bundle()
        state.putBoolean("connectionDetails", connectionView != null)
        state.putString("settingsPage", if (settingsPage == null) null else settingsPage!!.name)
        state.putBoolean(
            "restoreConversation",
            liveConversation != null || restoration.conversation,
        )
        state.putString("sessionPane", liveConversation?.intentPane?.name ?: restoration.pane.name)
        state.putBoolean(
            "sessionIntegrator",
            liveConversation?.integrator ?: restoration.integrator,
        )
        draftCheckpoint.saveState()
        try {
            state.putString("section", section.name)
            state.putString("project", projectId)
            state.putString(
                "factory",
                if (activeApiBase == null) restoration.endpoint else activeApiBase,
            )
            state.putBoolean("sessionArchive", sessionArchive)
            state.putString("viewQuery", viewQuery.toString())
            state.putString("openTicket", openTicket)
            state.putString("openRun", openRun)
            state.putString("openDirect", openDirect)
            state.putString("releaseDetail", releaseDetail)
            state.putBoolean("overviewPreview", overviewPreview)
            state.putBoolean("intentPreview", intentPreview)
            state.putBoolean("chatPreview", chatPreview)
            state.putBoolean("overviewSession", overviewSession)
            state.putInt("overviewStage", overviewStage)
            rememberOverviewScroll()
            state.putIntArray("overviewScrollY", overviewScrollY)
            state.putBooleanArray("overviewExpanded", overviewExpanded)
            state.putBoolean("compose", composing || restoration.compose)
            state.putString(
                "editIntent",
                if (editTicket == null) restoration.editor else editTicket!!.optString("id"),
            )
            state.putString("archive", archiveCommand)
            state.putLong("archiveAfter", archiveAfter)
            if (archiveRevision != null) state.putLong("archiveRevision", archiveRevision!!)
            val normalized = normalize(state)
            state.clear()
            state.putAll(normalized)
        } catch (e: Exception) {
            message("Ansicht konnte nicht gespeichert werden")
        }
        return state
    }

    public override fun onCreate(savedInstanceState: Bundle?) {
        var saved = savedInstanceState
        super.onCreate(saved)
        installAppLogs()
        vault = Vault(this)
        install(this)
        McpObservation.install(this)
        if (saved == null)
            saved = DevicePreferences.navigation(this)?.let(AndroidNavigationState::bundle)
        if (saved != null) saved = normalize(saved)
        if (saved != null) restoration.restore(snapshot(saved))
        connectionModel =
            ViewModelProvider(this).get<ConnectionViewModel>(ConnectionViewModel::class.java)
        conversationModel =
            ViewModelProvider(this).get<ConversationViewModel>(ConversationViewModel::class.java)
        projectConfiguration =
            ViewModelProvider(this).get(ProjectConfigurationViewModel::class.java).configuration
        projectValuesModel = ViewModelProvider(this).get(ProjectValuesViewModel::class.java).loader
        intentDetailsModel = ViewModelProvider(this).get(IntentDetailsViewModel::class.java)
        notificationPermission =
            registerForActivityResult(
                RequestPermission(),
                ActivityResultCallback { granted -> if (granted) startNotifications() },
            )
        documents =
            ActivityDocuments(
                this,
                object : ActivityDocuments.Host {
                    override fun composing(): Boolean {
                        return composing
                    }

                    override fun currentEditor(editor: SessionEditor): Boolean {
                        return liveConversation != null && liveConversation!!.editor == editor
                    }

                    override fun intentAttachment(uri: Uri) {
                        addImage(uri)
                    }

                    override fun archiveExport(uri: Uri) {
                        exportArchiveFile(uri)
                    }

                    override fun cancelArchiveExport() {
                        vault.put("archive-export", null)
                    }

                    override fun feedback(message: String) {
                        toast(message)
                    }

                    override fun error(message: String?) {
                        this@MainActivity.message(message)
                    }
                },
            )
        // The ViewModel retains the selected export across rotation.
        backNavigation = ActivityBackNavigation(this, { this.dismissFlyout() })
        if (saved != null) {
            selectProject(saved.getString("project"))
            archiveCommand = saved.getString("archive")
            archiveAfter = saved.getLong("archiveAfter")
            if (saved.containsKey("archiveRevision"))
                archiveRevision = saved.getLong("archiveRevision")
        }
        if (saved != null) {
            section = Section.restore(saved.getString("section"))
            sessionArchive = saved.getBoolean("sessionArchive")
            try {
                viewQuery = JSONObject(saved.getString("viewQuery", "{}"))
            } catch (malformed: JSONException) {
                viewQuery = JSONObject()
            }
            intentQuery = viewQuery.optString("q")
            intentBucket =
                when (viewQuery.optString("bucket")) {
                    "draft" -> 1
                    "archive" -> 2
                    else -> 0
                }
        }
        if (saved != null) {
            openTicket = saved.getString("openTicket")
            openRun = saved.getString("openRun")
            overviewPreview = saved.getBoolean("overviewPreview", true)
            intentPreview = saved.getBoolean("intentPreview", true)
            chatPreview = saved.getBoolean("chatPreview", true)
        }
        if (saved != null) {
            overviewSession = saved.getBoolean("overviewSession")
            overviewStage = saved.getInt("overviewStage")
            val scrollY = saved.getIntArray("overviewScrollY")
            if (scrollY != null && scrollY.size == OVERVIEW_STAGES.size) overviewScrollY = scrollY
            val expanded = saved.getBooleanArray("overviewExpanded")
            if (expanded != null && expanded.size == OVERVIEW_STAGES.size)
                overviewExpanded = expanded
        }
        if (saved != null) {
            openDirect = saved.getString("openDirect")
            releaseDetail = saved.getString("releaseDetail")
        }
        if (saved == null && opensOverview(getIntent())) resetToOverview()
        try {
            if (saved?.getString("settingsPage") == "LANGUAGE") {
                localLanguageSettings()
                if (vault.get("credentials") != null) refresh()
            } else if (vault.get("credentials") == null) login()
            else {
                if (administration.active) administrationSettings(administration.project)
                else if (saved != null && saved.getBoolean("connectionDetails")) connectionDetails()
                else if (saved != null && "APP" == saved.getString("settingsPage")) appSettings()
                else if (saved != null && "NOTIFICATIONS" == saved.getString("settingsPage"))
                    notificationSettings()
                refresh()
            }
        } catch (error: Exception) {
            login()
            message(error.message)
        }
    }

    public override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (opensOverview(intent)) {
            resetToOverview()
            if (snapshot != null) {
                overview()
                return
            }
        }
        try {
            if (vault.get("credentials") == null) {
                login()
                return
            }
        } catch (failure: Exception) {
            login()
            return
        }
        refresh()
    }

    override fun onStart() {
        super.onStart()
        foreground = true
        startSnapshotEvents(true)
        connectionHandler.post(connectionProbe)
        if (liveConversation != null) liveConversation!!.request(false)
        if (signInAttempt != null) signInAttempt!!.schedule(0)
        if (mergerTimeline != null) mergerTimeline!!.schedule(0)
    }

    override fun onStop() {
        foreground = false
        stopSnapshotEvents()
        connectionWatch++
        connectionHandler.removeCallbacks(connectionProbe)
        if (liveConversation != null) liveConversation!!.stop()
        if (signInAttempt != null) connectionHandler.removeCallbacks(signInAttempt!!)
        if (mergerTimeline != null) connectionHandler.removeCallbacks(mergerTimeline!!)
        super.onStop()
    }

    public override fun onDestroy() {
        cancelNavigationLoad()
        statisticsDialog?.close()
        if (releaseOutput != null) releaseOutput!!.dismiss()
        if (validationOutput != null) validationOutput!!.dismiss()
        if (nativeScriptOutput != null) nativeScriptOutput!!.dismiss()
        if (toolOutput != null) toolOutput!!.dismiss()
        if (archiveImageDialog != null) archiveImageDialog!!.dismiss()
        if (liveConversation != null) {
            if (isFinishing) leaveUnusedChat(liveConversation!!)
            liveConversation!!.close()
        }
        super.onDestroy()
    }

    internal var wasConnected = false

    internal var lastConnectionFailure: String? = null

    fun confirmProjectDeletion(project: JSONObject): Dialog {
        val dialog =
            ProjectDeletionDialog(
                this,
                project.optString("name"),
                commit@{ typed ->
                    try {
                        write(
                            "DELETE",
                            projectPath(project),
                            JSONObject()
                                .put("request_id", UUID.randomUUID().toString())
                                .put("expected_revision", project.getLong("revision"))
                                .put("confirm_name", typed),
                        )
                        return@commit true
                    } catch (e: Exception) {
                        toast("Projekt konnte nicht gelöscht werden.")
                        return@commit false
                    }
                },
            )
        dialog.show()
        return dialog
    }

    @Synchronized
    internal fun api(): Api {
        val c = vault.get("credentials")
        if (c == null) throw Exception("Bitte anmelden")
        val base = c.getString("base")
        val token = c.getString("token")
        if (activeApi == null || (base != activeApiBase) || (token != activeApiToken)) {
            activeApiBase = base
            activeApiToken = token
            val log = componentLog
            activeApi = Api(base, token, { line -> ui { recordGuiLog(log, line) } })
        }
        return activeApi!!
    }

    internal inner class SignInAttempt(
        val candidate: Api,
        val secret: String?,
        val form: LoginFormState,
    ) : Runnable {
        var reading: Boolean = false

        fun active(active: Boolean) {
            form.active = active
        }

        fun show(text: String, kind: LoginNoticeKind = LoginNoticeKind.WORKING) {
            form.notice = LoginNotice(text, kind)
        }

        fun finish(reason: String) {
            if (signInAttempt != this) return
            connectionHandler.removeCallbacks(this)
            signInAttempt = null
            active(false)
            show(reason, if (reason.isEmpty()) LoginNoticeKind.NONE else LoginNoticeKind.ERROR)
            toast(reason)
        }

        fun schedule(delay: Long) {
            if (foreground && !reading && signInAttempt == this) {
                connectionHandler.removeCallbacks(this)
                connectionHandler.postDelayed(this, delay)
            }
        }

        override fun run() {
            if (!foreground || reading || signInAttempt != this) return
            reading = true
            show("Die Verbindung zur Factory wird aufgebaut …")
            recordGuiLog(componentLog, "Verbindung zur Factory wird aufgebaut …")
            background(
                execute@{
                    try {
                        val pending = vault.get("pending")
                        if (pending != null && candidate.base != pending.getString("base")) {
                            ui {
                                finish("Ein ausstehender Auftrag gehört zu einer anderen Factory.")
                            }
                            return@execute
                        }
                        val fresh = candidate.view(JSONObject().put("view", "metadata"))
                        ui {
                            if (signInAttempt != this) return@ui
                            try {
                                val previous = vault.get("credentials")
                                val newFactory =
                                    previous == null || candidate.base != previous.optString("base")
                                vault.put(
                                    "credentials",
                                    JSONObject().put("base", candidate.base).put("token", secret),
                                )
                                connectionModel.clear()
                                stopService(Intent(this@MainActivity, EventService::class.java))
                                finish("")
                                if (newFactory) {
                                    selectProject(null)
                                    section = Section.OVERVIEW
                                }
                                refresh(fresh)
                            } catch (failure: Exception) {
                                finish("Die Factory-Anmeldung konnte nicht gespeichert werden.")
                            }
                        }
                    } catch (failure: Exception) {
                        ui {
                            if (signInAttempt != this) return@ui
                            reading = false
                            recordGuiLog(
                                componentLog,
                                "Factory-Verbindungsaufbau fehlgeschlagen: " +
                                    connectionFailureReason(failure),
                            )
                            if (Api.retrySignIn(failure)) {
                                show(
                                    "Die Factory antwortet gerade nicht. Die Anmeldung wird automatisch wiederholt.",
                                    LoginNoticeKind.WAITING,
                                )
                                schedule(10000)
                            } else if (
                                failure is HttpFailure &&
                                    (failure.status == 401 || failure.status == 403)
                            ) {
                                finish("Zugang abgelehnt. Prüfe den Zugangsschlüssel.")
                            } else if (failure is IncompatibleServer) {
                                finish(failure.message!!)
                            } else
                                finish(
                                    "Anmeldung fehlgeschlagen. Prüfe die Factory-Adresse und Verbindung."
                                )
                        }
                    }
                }
            )
        }
    }

    internal var viewQuery = JSONObject()

    internal var viewKey = ""

    internal var intentQuery = ""

    internal var intentStateIncompatible = false

    internal var intentBucket = 0

    internal data class ProjectAgent(
        val key: String?,
        val name: String?,
        val icon: Int,
        val description: String?,
    )

    internal data class ProjectAgentStatus(val label: String?, val color: Int)

    internal val agentCleanupErrors: MutableMap<String, String> = HashMap<String, String>()

    internal class OverviewTarget(private val update: (List<PreviewLine>) -> Unit) {
        fun show(lines: List<PreviewLine>) {
            update(lines)
        }
    }

    internal var validationOutput: ValidationOutputDialog? = null

    internal var nativeScriptOutput: NativeScriptOutputDialog? = null

    internal var toolOutput: ToolOutputDialog? = null

    internal var releaseHistoryBefore: String? = null

    internal data class SessionControls(
        val path: String?,
        val blocked: String?,
        val discussion: JSONObject?,
        val discussionBlocked: String?,
        val takeOver: Boolean,
        val handoff: Boolean,
        val handoffBlocked: String?,
    ) {
        fun showHandoffLink(writeBlocked: String?): Boolean =
            handoff && handoffBlocked == null && writeBlocked == null
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        return handleInterruptKey(event) || super.onKeyDown(keyCode, event)
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        return handleInterruptKey(event) || super.onKeyUp(keyCode, event)
    }

    companion object {
        internal const val INTENT_RUNNER_CAPABILITY = "intent-runner-selection-v1"

        internal const val INTENT_GRILL_ME_CAPABILITY = "intent-grill-me-v1"

        internal val OVERVIEW_STAGES =
            arrayOf<String>("Orchestrator", "Implementer", "Validierung", "Warten auf Abnahme")

        internal val OVERVIEW_ICONS =
            intArrayOf(
                R.drawable.ic_robot,
                R.drawable.ic_robot,
                R.drawable.ic_shield_check,
                R.drawable.ic_check_circle,
            )

        // UI thread only; keep across Activity recreation as well as transcript rebuilds.
        internal val LOGGED_BLUE_PROMPT_COMMANDS: MutableSet<String> = HashSet<String>()

        internal const val MANUAL_PROMPT = "/manual-prompt"

        internal const val DISCUSSION_PROMPT = "/discussion-prompt"

        internal const val IMPLEMENTATION_PROMPT = "/implementation-prompt"

        internal const val QUEUED_PROMPT = "/queued-prompt"

        internal val PROJECT_AGENTS =
            arrayOf<ProjectAgent?>(
                ProjectAgent(
                    "orchestrator",
                    "Orchestrator",
                    R.drawable.ic_funnel_simple,
                    "Ordnet Intents ein und wählt den nächsten Schritt.",
                ),
                ProjectAgent(
                    "implementer",
                    "Implementer",
                    R.drawable.ic_pencil_simple,
                    "Setzt die Änderungen eines Intents um.",
                ),
                ProjectAgent(
                    "reviewer",
                    "Reviewer",
                    R.drawable.ic_shield_check,
                    "Prüft das Ergebnis eines Intents.",
                ),
                ProjectAgent(
                    "merger",
                    "Integrator",
                    R.drawable.ic_plugs_connected,
                    "Integriert geprüfte Änderungen.",
                ),
                ProjectAgent(
                    "memorizer",
                    "Memorizer",
                    R.drawable.ic_tray,
                    "Speichert wiederverwendbare Erkenntnisse.",
                ),
                ProjectAgent(
                    "supervisor",
                    "Supervisor",
                    R.drawable.ic_pulse,
                    "Prüft laufende Arbeit auf Blockaden.",
                ),
            )

        fun previewableImage(file: JSONObject): Boolean =
            when (file.optString("mime")) {
                "image/png",
                "image/jpeg",
                "image/gif",
                "image/webp" -> true
                else -> false
            }

        internal const val TAB_LIST_GAP = 12
    }
}
