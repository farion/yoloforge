package dev.yoloforge.mobile

import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.core.view.isVisible
import androidx.core.view.size
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.ConversationHistory.sources
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.ProjectAutomation.TaskList
import dev.yoloforge.mobile.ProjectAutomation.TimelineEntry
import dev.yoloforge.mobile.ProjectUsage.read
import org.json.JSONObject

internal class ActivityMergerTimeline(
    internal val owner: MainActivity,
    val project: String?,
    var focusIntegration: Long,
    val timeline: LinearLayout,
    val status: CollectionContent,
    val retryMerger: ConversationActionView,
) : Runnable {
    constructor(
        owner: MainActivity,
        project: String,
        timeline: LinearLayout,
    ) : this(
        owner,
        project,
        -1,
        timeline,
        CollectionContent(owner),
        ConversationActionView(owner),
    ) {
        intentScoped = true
    }

    private var intentScoped = false

    private fun current(): Boolean =
        owner.mergerTimeline === this || owner.liveConversation?.intentMerger === this

    private fun redraw() {
        lastView?.let { if (intentScoped) renderIntent(it, nativePage!!) else render(it) }
    }

    fun renderIntent(view: JSONObject, page: ConversationHistory.Page) {
        intentScoped = true
        lastView = view
        val owned =
            IntentFlow.records(view.optJSONArray("tasks"))
                .map { "integration/${it.optLong("integration")}" }
                .toSet()
        tasks.tasks.keys.retainAll(owned)
        tasks.commands.values.removeIf { it !in owned }
        nativePage =
            ConversationHistory.Page(
                ProjectAutomation.ownedMessages(view, page.messages),
                page.hasOlder,
                page.confirmedEmpty,
                page.prompts,
            )
        invalidateTaskGit(view)
        for (command in records(owner.array("commands"))) {
            IntentFlow.spec(command)?.let { specs[command.optString("id")] = it }
        }
        timeline.removeAllViews()
        showIntentTimeline(view)
    }

    private fun showIntentTimeline(view: JSONObject) {
        with(owner) {
            val all = tasks.update(view, ProjectAutomation.timeline(view), nativePage!!.messages)
            for (task in all) {
                val integration = task.metadata?.optLong("integration") ?: continue
                val next = taskGitNext[integration] ?: view.optLong("git_next_before")
                val error = taskGitErrors[integration]
                if (error != null)
                    collectionContent(timeline, listOf(error)) {
                        IntentLiteralScreen(error, FactoryStyle.RED)
                    }
                if ((next > 0 || error != null) && integration !in taskGitLoading) {
                    button(
                        timeline,
                        if (error == null) "Ältere Git-Aufrufe laden" else "Erneut versuchen",
                        action = { taskGit(integration, next) },
                    )
                }
            }
            val entries = ProjectAutomation.flatSteps(all)
            val factoryRows =
                ActivityAutomationRows(owner, entries, timeline, expanded, project, true)
            var renderer: OpenCodeTranscript? = null
            var source: String? = null
            for (message in nativePage!!.messages) {
                renderer = factoryRows.before(message, renderer)
                if (source != message.source || renderer == null) {
                    renderer?.finish(false)
                    source = message.source
                    renderer =
                        OpenCodeTranscript(
                                timeline,
                                specs[source],
                                expanded,
                                { owner.previewArchiveImage(it) },
                                false,
                                toolLinks(source),
                                fileLinks(source),
                                owner.snapshot?.optJSONArray("_model_accesses"),
                            )
                            .execution(find("commands", source))
                }
                val id = message.value.optString("id", source + "/" + message.sequence)
                renderer.append(
                    message.value,
                    id,
                    mutableListOf<OpenCodeQuestion>(),
                    nativePage!!.prompts[id],
                )
            }
            renderer?.finish()
            factoryRows.rest()
        }
    }

    private fun invalidateTaskGit(view: JSONObject) {
        for (metadata in IntentFlow.records(view.optJSONArray("tasks"))) {
            val id = metadata.optLong("integration")
            val previous = tasks.tasks["integration/$id"]?.metadata ?: continue
            val old = IntentFlow.child(previous, "progress")
            val next = IntentFlow.child(metadata, "progress")
            if (
                IntentFlow.field(old, "status") != IntentFlow.field(next, "status") ||
                    IntentFlow.field(old, "commit") != IntentFlow.field(next, "commit") ||
                    old?.optBoolean("working") != next?.optBoolean("working")
            ) {
                taskGitNext.remove(id)
                taskGitErrors.remove(id)
            }
        }
    }

    val expanded: MutableSet<String> = HashSet<String>()

    val tasks: TaskList = TaskList()

    val taskGitNext: MutableMap<Long?, Long?> = HashMap<Long?, Long?>()

    val taskGitLoading: MutableSet<Long?> = HashSet<Long?>()

    val taskGitErrors: MutableMap<Long?, String> = HashMap<Long?, String>()

    var lastView: JSONObject? = null

    val history: ConversationArchiveReader = ConversationArchiveReader(readPrompts = true)

    val specs: MutableMap<String, JSONObject> = HashMap<String, JSONObject>()

    var nativePage: ConversationHistory.Page? =
        with(owner) {
            with(this@ActivityMergerTimeline) {
                ConversationHistory.Page(mutableListOf<ConversationHistory.Message>(), false, false)
            }
        }

    var nativeRoot: String = ""

    var older: Boolean = false

    var before: Long = 0

    var tasksBefore: Long = 0

    var clearedThrough: Long = 0

    var reading: Boolean = false

    var renderedPage: String? = null

    var root: String? = ""

    fun schedule(delay: Long) {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                if (foreground && !reading && mergerTimeline == this) {
                    connectionHandler.removeCallbacks(this)
                    connectionHandler.postDelayed(this, delay)
                }
            }
        }
    }

    fun page(cursor: Long) {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                before = cursor
                schedule(0)
            }
        }
    }

    fun taskGit(integration: Long, cursor: Long) {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                if (!taskGitLoading.add(integration)) return
                taskGitErrors.remove(integration)
                background {
                    try {
                        val body =
                            JSONObject().put("timeline", true).put("git_integration", integration)
                        if (cursor > 0) body.put("git_before", cursor)
                        val view =
                            api().request("POST", "/v1/projects/" + project + "/merger/open", body)
                        ui {
                            taskGitLoading.remove(integration)
                            if (!current()) return@ui
                            taskGitNext.put(integration, view.optLong("git_next_before"))
                            tasks.update(
                                if (intentScoped) lastView!! else view,
                                ProjectAutomation.timeline(view),
                                mutableListOf<ConversationHistory.Message>(),
                            )
                            renderedPage = null
                            redraw()
                        }
                    } catch (failure: Exception) {
                        ui {
                            taskGitLoading.remove(integration)
                            taskGitErrors.put(
                                integration,
                                "Git-Aufrufe konnten nicht geladen werden: " +
                                    failure.javaClass.getSimpleName(),
                            )
                            if (current()) {
                                renderedPage = null
                                redraw()
                            }
                        }
                    }
                }
            }
        }
    }

    override fun run() {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                if (mergerTimeline != this || !foreground || reading) return
                if (!online) {
                    bindRetry(
                        "Integrator-Vorbereitung erneut starten",
                        "Keine Verbindung zur Factory.",
                    )
                    notice(
                        "Keine Verbindung zur Factory. Der Abruf wird nach der Wiederverbindung fortgesetzt."
                    )
                    schedule(3000)
                    return
                }
                val cursor = before
                val taskCursor = tasksBefore
                val readOlder = older
                older = false
                reading = true
                background {
                    try {
                        val body = JSONObject().put("timeline", true)
                        if (cursor > 0) body.put("git_before", cursor)
                        if (taskCursor > 0) body.put("tasks_before", taskCursor)
                        val client = api()
                        val view =
                            client.request("POST", "/v1/projects/" + project + "/merger/open", body)
                        var agents: JSONObject? = null
                        try {
                            agents =
                                client.request("GET", "/v1/projects/" + project + "/agents", null)
                        } catch (failure: Exception) {
                            Log.w("YoloForge", "Cleanup status read failed", failure)
                        }
                        val cleanupStatus = agents
                        val root = IntentFlow.field(view, "root")
                        var messages: ConversationHistory.Page? = null
                        var archiveError: String? = null
                        val promptSpecs: MutableMap<String, JSONObject> =
                            HashMap<String, JSONObject>()
                        if (!root.isEmpty())
                            try {
                                val context =
                                    client.optionalObject(
                                        "/v1/desktop/sessions/" + root + "/context"
                                    )
                                val sources: MutableList<String> = ArrayList<String>()
                                var active = ""
                                for (command in
                                    records(
                                        if (context == null) null
                                        else context.optJSONArray("commands")
                                    )) {
                                    if (
                                        !IntentFlow.agent(command) ||
                                            "pending" == command.optString("state")
                                    )
                                        continue
                                    val id = command.getString("id")
                                    sources.add(id)
                                    promptSpecs.put(id, IntentFlow.spec(command)!!)
                                    if ("accepted" == command.optString("state")) active = id
                                }
                                if (sources.isEmpty()) sources.add(root)
                                messages =
                                    if (readOlder) history.older(client)
                                    else history.read(client, sources, false, active)
                            } catch (failure: Exception) {
                                archiveError =
                                    "OpenCode-Verlauf konnte nicht geladen werden. Der Abruf wird wiederholt."
                            }
                        val loaded = messages
                        val error = archiveError
                        ui {
                            if (mergerTimeline != this) return@ui
                            if (cleanupStatus != null)
                                reportAgentCleanupErrors(project, cleanupStatus)
                            if (root != nativeRoot) {
                                nativeRoot = root
                                nativePage =
                                    ConversationHistory.Page(
                                        mutableListOf<ConversationHistory.Message>(),
                                        false,
                                        false,
                                    )
                                specs.clear()
                            }
                            if (loaded != null) nativePage = loaded
                            specs.putAll(promptSpecs)
                            if (taskCursor != tasksBefore) {
                                reading = false
                                schedule(0)
                                return@ui
                            }
                            complete(cursor, view, null)
                            if (error != null)
                                notice(if (status.isVisible) statusText + "\n" + error else error)
                        }
                    } catch (failure: Exception) {
                        val reason =
                            if (failure is HttpFailure) "HTTP " + failure.status
                            else failure.javaClass.getSimpleName()
                        ui { complete(cursor, null, reason) }
                    }
                }
            }
        }
    }

    private var statusText = "Integrator-Daten werden geladen …"

    private fun bindRetry(title: String, blocked: String?) {
        retryMerger.show(
            title,
            blocked,
            action = {
                with(owner) {
                    try {
                        write("/v1/projects/$project/merger/retry", newRequest())
                    } catch (_: Exception) {
                        toast("Integrator-Wiederholung konnte nicht vorbereitet werden.")
                    }
                }
            },
        )
    }

    fun notice(text: String) {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                statusText = text
                status.show(listOf(text)) { IntentLiteralScreen(text, FactoryStyle.MUTED) }
                status.setVisibility(if (text.isEmpty()) View.GONE else View.VISIBLE)
                if (!text.isEmpty() && status.getParent() == null) {
                    val item = column()
                    timeline.addView(item)
                    collectionContent(item, listOf("Sync durchführen")) {
                        IntentLiteralScreen("Sync durchführen")
                    }
                    item.addView(status)
                }
            }
        }
    }

    fun complete(cursor: Long, view: JSONObject?, error: String?) {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                reading = false
                if (mergerTimeline != this) return
                if (cursor != before) {
                    schedule(0)
                    return
                }
                if (error != null) {
                    notice(
                        "Integrator-Daten konnten nicht geladen werden (" +
                            error +
                            "). Der Abruf wird wiederholt."
                    )
                    schedule(10000)
                    return
                }
                render(requireNotNull(view))
                schedule(3000)
            }
        }
    }

    fun render(view: JSONObject) {
        with(this@ActivityMergerTimeline.owner) {
            with(this@ActivityMergerTimeline) {
                val cleared = view.optLong("cleared_through_ms")
                if (cleared < clearedThrough) return
                if (cleared > clearedThrough) {
                    clearedThrough = cleared
                    expanded.clear()
                    taskGitNext.clear()
                    taskGitErrors.clear()
                    taskGitLoading.clear()
                    renderedPage = null
                }
                lastView = view
                root = IntentFlow.field(view, "root")
                val focus =
                    if (focusIntegration < 0) null
                    else ProjectAutomation.validationToOpen(view, focusIntegration)
                if (focus != null) {
                    focusIntegration = -1
                    openValidation(focus)
                }
                if (validationOutput != null) validationOutput!!.refresh(view)
                val pageKey = before.toString() + ":" + view
                val blocker = IntentFlow.field(view, "blocker")
                val entries = ProjectAutomation.timeline(view)
                invalidateTaskGit(view)
                if (nativeScriptOutput != null) nativeScriptOutput!!.refresh(entries)
                if (toolOutput != null) toolOutput!!.refresh(nativePage!!.messages)
                val progress = IntegrationPresentation.integrationProgress(view)
                val retry =
                    mutableListOf<String>("workspace_failed", "prompt_unconfirmed")
                        .contains(blocker)
                retryMerger.setVisibility(if (retry) View.VISIBLE else View.GONE)
                bindRetry(
                    if ("prompt_unconfirmed" == blocker) "Auftragszustellung erneut prüfen"
                    else "Integrator-Vorbereitung erneut starten",
                    if (online) null else "Keine Verbindung zur Factory.",
                )
                notice(
                    if (!blocker.isEmpty()) ProjectAutomation.blocker(blocker)
                    else if (focusIntegration >= 0)
                        "Für diese Integration liegt noch kein Prüfprotokoll vor."
                    else if (view.optBoolean("preparing"))
                        "Der Integrator bereitet seinen Arbeitsbereich vor."
                    else if (entries.isEmpty() && progress == null && root!!.isEmpty())
                        "Noch keine Integrator-Schritte vorhanden."
                    else ""
                )
                if (
                    pageKey == renderedPage &&
                        nativePage!!.messages == renderedMessages &&
                        nativePage!!.prompts == renderedPrompts &&
                        nativePage!!.hasOlder == renderedOlder
                )
                    return
                renderedPage = pageKey
                renderedMessages = nativePage!!.messages
                renderedPrompts = nativePage!!.prompts
                renderedOlder = nativePage!!.hasOlder
                val logOffsets: MutableMap<String, Int?> = HashMap<String, Int?>()
                for (i in 0..<timeline.size) {
                    val item = timeline.getChildAt(i)
                    val key = item.tag as? String
                    val log = (item as? LinearLayout)?.getChildAt(1) as? ScrollView
                    if (key != null && item is LinearLayout && log != null && log.isVisible)
                        logOffsets.put(key, log.getScrollY())
                }
                timeline.removeAllViews()
                if (before > 0) button(timeline, "Neueste Factory-Schritte", action = { page(0) })
                val next = view.optLong("git_next_before")
                if (next > 0) button(timeline, "Ältere Factory-Schritte", action = { page(next) })
                if (tasksBefore > 0)
                    button(
                        timeline,
                        "Neueste Integrationen",
                        action = {
                            tasksBefore = 0
                            schedule(0)
                        },
                    )
                val taskNext = view.optLong("tasks_next_before")
                if (taskNext > 0)
                    button(
                        timeline,
                        "Ältere Integrationen",
                        action = {
                            tasksBefore = taskNext
                            schedule(0)
                        },
                    )
                if (nativePage!!.hasOlder)
                    button(
                        timeline,
                        "Ältere OpenCode-Einträge laden …",
                        action = {
                            older = true
                            schedule(0)
                        },
                    )
                if (statusText.isNotEmpty()) {
                    val item = column()
                    timeline.addView(item)
                    collectionContent(item, listOf("Sync durchführen")) {
                        IntentLiteralScreen("Sync durchführen")
                    }
                    (status.parent as? ViewGroup)?.removeView(status)
                    (retryMerger.parent as? ViewGroup)?.removeView(retryMerger)
                    item.addView(status)
                    item.addView(retryMerger)
                }
                showTasks(view, entries)
                for (saved in logOffsets.entries) {
                    val item = timeline.findViewWithTag<View?>(saved.key)
                    val log = (item as? LinearLayout)?.getChildAt(1) as? ScrollView
                    if (log != null) log.post { log.scrollTo(0, requireNotNull(saved.value)) }
                }
            }
        }
    }

    private fun showTasks(view: JSONObject, entries: MutableList<TimelineEntry>) {
        with(owner) {
            with(this@ActivityMergerTimeline) {
                for (task in tasks.update(view, entries, nativePage!!.messages)) {
                    var complete = task.complete()
                    var commandFailed = false
                    var current = task.current()
                    if (task.metadata == null) {
                        val messages: MutableList<ConversationHistory.Message> =
                            ArrayList<ConversationHistory.Message>(task.messages.values)
                        val command =
                            if (messages.isEmpty()) null
                            else find("commands", messages.get(0).source)
                        if (command != null) {
                            val state = command.optString("state")
                            commandFailed = "failed" == state
                            complete = mutableListOf<String>("succeeded", "failed").contains(state)
                            current =
                                when (state) {
                                    "pending" -> "Integrator-Agent eingereiht"
                                    "accepted" -> "Integrator-Agent läuft"
                                    "succeeded" -> "Integrator-Agent hat seinen Lauf abgeschlossen"
                                    "failed" -> "Integrator-Agent fehlgeschlagen"
                                    else -> state
                                }
                        } else if (!task.steps.isEmpty()) {
                            complete =
                                task.steps.values.stream().allMatch { entry ->
                                    ProjectAutomation.stepDone(entry)
                                }
                            val last =
                                ArrayList<TimelineEntry>(task.steps.values).get(task.steps.size - 1)
                            current =
                                if (task.key.startsWith("git-batch/"))
                                    (if (last.value.optBoolean("batch_failed"))
                                        "Git-Aufrufe beendet · nicht alle mit Exit 0"
                                    else "Git-Aufrufe mit Exit 0 abgeschlossen")
                                else if ("git_operations" == last.kind)
                                    IntegrationPresentation.gitStatus(last.value)
                                else "Schritte abgeschlossen"
                        } else current = "Wartet auf den Integrator"
                    }
                    val taskRenderer =
                        OpenCodeTranscript(
                            timeline,
                            null,
                            expanded,
                            { descriptor -> owner.previewArchiveImage(descriptor) },
                            false,
                            null,
                            null,
                            owner.snapshot?.optJSONArray("_model_accesses"),
                        )
                    val title = task.title()
                    if (complete && task.metadata == null) current = ""
                    val caption =
                        SpannableString(title + (if (current.isEmpty()) "" else " · " + current))
                    val failed =
                        commandFailed ||
                            task.metadata != null &&
                                !IntentFlow.field(
                                        IntentFlow.child(task.metadata, "progress"),
                                        "blocker",
                                    )
                                    .isEmpty() ||
                            (task.metadata == null &&
                                task.steps.values.stream().anyMatch { entry ->
                                    ProjectAutomation.stepFailed(entry) ||
                                        entry!!.value.optBoolean("batch_failed")
                                })
                    if (!current.isEmpty())
                        caption.setSpan(
                            ForegroundColorSpan(
                                if (failed) FactoryStyle.RED
                                else if (complete) FactoryStyle.GREEN
                                else if (task.waiting()) FactoryStyle.AMBER else FactoryStyle.BLUE
                            ),
                            title.length + 3,
                            caption.length,
                            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                        )
                    val item =
                        taskRenderer.taskGroup(
                            caption,
                            "task/" + task.key,
                            if (failed) -1
                            else if (complete) 1
                            else if (task.waiting()) OpenCodeTranscript.TASK_WAITING else 0,
                            { body ->
                                if (task.metadata != null) {
                                    val integration = task.metadata!!.optLong("integration")
                                    val gitError = taskGitErrors.get(integration)
                                    if (gitError != null) {
                                        collectionContent(body, listOf(gitError)) {
                                            IntentLiteralScreen(gitError, FactoryStyle.RED)
                                        }
                                        button(
                                            body,
                                            "Erneut versuchen",
                                            action = {
                                                taskGit(
                                                    integration,
                                                    taskGitNext.getOrDefault(integration, 0L)!!,
                                                )
                                            },
                                        )
                                    } else if (!taskGitNext.containsKey(integration)) {
                                        collectionContent(
                                            body,
                                            listOf("Git-Aufrufe werden geladen …"),
                                        ) {
                                            IntentLiteralScreen(
                                                "Git-Aufrufe werden geladen …",
                                                FactoryStyle.MUTED,
                                            )
                                        }
                                        taskGit(integration, 0)
                                    } else if (taskGitNext.get(integration)!! > 0)
                                        button(
                                            body,
                                            "Ältere Git-Aufrufe laden",
                                            action = {
                                                taskGit(integration, taskGitNext.get(integration)!!)
                                            },
                                        )
                                }
                                val steps: MutableList<TimelineEntry> =
                                    ArrayList<TimelineEntry>(task.steps.values)
                                steps.sortBy { it.time }
                                val factoryRows: ActivityAutomationRows =
                                    ActivityAutomationRows(
                                        this@ActivityMergerTimeline.owner,
                                        steps,
                                        body,
                                        expanded,
                                        project,
                                    )
                                val jobs = task.agentMessages()
                                for (job in jobs.entries) {
                                    factoryRows.before(job.value.get(0), null)
                                    val transcript = column()
                                    val source = job.key
                                    val command = find("commands", source)
                                    val state =
                                        if (command == null) "" else command.optString("state")
                                    val stepCaption =
                                        if (state.isEmpty()) "Integrator-Agent · OpenCode"
                                        else
                                            ProjectAutomation.intentIntegrationCommand(state, false)
                                    val stepKey = "task-agent/" + source
                                    body.addView(
                                        taskRenderer.taskGroup(
                                            stepCaption,
                                            stepKey,
                                            { details ->
                                                details.addView(
                                                    transcript,
                                                    LinearLayout.LayoutParams(-1, -2),
                                                )
                                                val renderer =
                                                    OpenCodeTranscript(
                                                            transcript,
                                                            specs.get(source),
                                                            expanded,
                                                            { descriptor ->
                                                                owner.previewArchiveImage(
                                                                    descriptor
                                                                )
                                                            },
                                                            false,
                                                            toolLinks(source),
                                                            fileLinks(source),
                                                            owner.snapshot?.optJSONArray(
                                                                "_model_accesses"
                                                            ),
                                                        )
                                                        .execution(command)
                                                for (row in job.value) {
                                                    val id =
                                                        row.value.optString(
                                                            "id",
                                                            source + "/" + row.sequence,
                                                        )
                                                    renderer.append(
                                                        row.value,
                                                        id,
                                                        mutableListOf<OpenCodeQuestion>(),
                                                        nativePage!!.prompts.get(id),
                                                    )
                                                }
                                                renderer.finish()
                                            },
                                        ),
                                        LinearLayout.LayoutParams(-1, -2),
                                    )
                                }
                                factoryRows.rest()
                                if (task.metadata != null && !task.complete()) {
                                    val state =
                                        IntentFlow.child(task.metadata, "progress")!!.optString(
                                            "status"
                                        )
                                    val hint =
                                        if (task.repairing()) "Validierung wiederholen"
                                        else if ("queued" == state) "Validierung ausführen"
                                        else null
                                    if (hint != null)
                                        collectionContent(body, listOf(hint)) {
                                            IntentLiteralScreen(hint, FactoryStyle.MUTED)
                                        }
                                    collectionContent(body, listOf("In Factory-Stand übernehmen")) {
                                        IntentLiteralScreen(
                                            "In Factory-Stand übernehmen",
                                            FactoryStyle.MUTED,
                                        )
                                    }
                                }
                            },
                        )
                    timeline.addView(item, LinearLayout.LayoutParams(-1, -2))
                }
            }
        }
    }

    var renderedMessages: List<ConversationHistory.Message> =
        with(owner) {
            with(this@ActivityMergerTimeline) { mutableListOf<ConversationHistory.Message>() }
        }

    var renderedPrompts: Map<String, TranscriptPrompt.Metadata> =
        with(owner) {
            with(this@ActivityMergerTimeline) { mapOf<String, TranscriptPrompt.Metadata>() }
        }

    var renderedOlder: Boolean = false
}
