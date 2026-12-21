package dev.yoloforge.mobile

import android.util.Log
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ConversationHistory.sources
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.OverviewTarget
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.OpenCodeTranscript.PreviewLine
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.PromptDelivery.actions
import dev.yoloforge.mobile.PromptDelivery.target
import java.util.function.BooleanSupplier
import java.util.function.Consumer
import org.json.JSONObject

internal fun MainActivity.loadOverviewText(
    flow: IntentFlow,
    run: JSONObject,
    target: OverviewTarget
) {
    val id = run.optString("id")
    val cached = overviewText.get(id)
    if (cached != null) target.show(cached)
    if (overviewText.isFresh(id)) return
    if (!online) return
    overviewTargets.computeIfAbsent(id) { key -> ArrayList<dev.yoloforge.mobile.MainActivity.OverviewTarget>() }!!
        .add(target)
    if (!overviewReading.add(id)) return
    val source = snapshot
    val sources: List<String> = sources(flow, run)
    previewRead(MainActivity.Work execute@{
        var page: ConversationHistory.Page? = null
        try {
            page = ConversationHistory.Reader()
                .read(api(), sources, false, if (IntentFlow.live(run)) id else "")
        } catch (e: Exception) {
            Log.w("YoloForge", "Overview preview read failed", e)
        }
        val result = page
        ui(Runnable ui@{
            overviewReading.remove(id)
            val targets = overviewTargets.remove(id)
            if (targets == null) return@ui
            if (source !== snapshot) {
                val current = IntentFlow(snapshot)
                val currentRun = current.find("commands", id)
                if (currentRun != null) for (waiting in targets) loadOverviewText(
                    current,
                    currentRun,
                    waiting
                )
                return@ui
            }
            if (result == null) return@ui
            val transcript = LinearLayout(this)
            var renderer: OpenCodeTranscript? = null
            var execution: String? = null
            for (row in result.messages()) {
                if (row.source() != execution) {
                    if (renderer != null) renderer.finish(false)
                    execution = row.source()
                    renderer = OpenCodeTranscript(
                        transcript,
                        IntentFlow.spec(flow.find("commands", execution)),
                        HashSet<String>(),
                        Consumer { file -> })
                        .execution(flow.find("commands", execution))
                }
                renderer!!.append(
                    row.value(),
                    row.value().optString("id", execution + "/" + row.sequence())
                )
            }
            if (renderer != null) renderer.finish()
            val lines: List<PreviewLine> =
                OpenCodeTranscript.Companion.previewLines(transcript)
            overviewText.put(id, lines)
            for (waiting in targets) waiting.show(lines)
        })
    })
}

internal fun MainActivity.openProjectEngineer(project: String?) {
    val existing = ProjectEngineer.direct(array("directs"), project)
    if (existing != null && !IntentFlow.field(existing, "root_command_id").isEmpty()) {
        directSession(existing)
        return
    }
    releaseWrite("POST", "/v1/projects/" + project + "/project-engineer", null)
}

internal fun MainActivity.factoryAgentNotice(agent: String?): CollectionContent {
    val text = "Der " + agent + " ist ein Factory-Agent und kann nicht direkt gesteuert werden."
    return CollectionContent(this).apply { show(listOf(text)) { FactoryAgentNoticeScreen(text) } }
}

internal fun MainActivity.projectMerger(project: String, validationIntegration: Long = -1) {
    val header = conversationScreen(
        "Integrator",
        Runnable { this.showSection() },
        find("projects", project)
    )
    val timeline = conversationTranscript()
    if (!IntentFlow(snapshot).supports(ProjectAutomation.MERGER_CAPABILITY)) {
        val hint = "Diese Factory-Version unterstützt den Integrator noch nicht."
        collectionContent(timeline, listOf(hint)) { IntentLiteralScreen(hint) }
        return
    }
    val status = CollectionContent(this).apply {
        val text = "Integrator-Daten werden geladen …"
        show(listOf(text)) { IntentLiteralScreen(text, FactoryStyle.MUTED) }
    }
    val loading = column()
    timeline.addView(loading)
    collectionContent(loading, listOf("Integrator-Verlauf laden")) { IntentLiteralScreen("Integrator-Verlauf laden") }
    loading.addView(status)
    val retryMerger = ConversationActionView(this)
    retryMerger.setVisibility(View.GONE)
    retryMerger.show("Integrator-Vorbereitung erneut starten", null, Runnable {
        try {
            write("/v1/projects/" + project + "/merger/retry", newRequest())
        } catch (failure: Exception) {
            toast("Integrator-Wiederholung konnte nicht vorbereitet werden.")
        }
    })
    mergerTimeline = ActivityMergerTimeline(
        this@projectMerger,
        project,
        validationIntegration,
        timeline,
        status,
        retryMerger
    )
    val active = mergerTimeline
    val actions = iconButton(header, R.drawable.ic_dots_three, "OpenCode-Aktionen", null)
    OverflowMenu.Companion.bind(actions, Consumer { menu ->
        val blocked =
            if (!online) "Keine Verbindung zur Factory." else if (!IntentFlow(snapshot).supports(
                    "session-options-v1"
                )
            ) "Factory aktualisieren." else if (active!!.root!!.isEmpty()) "Die OpenCode-Session wurde noch nicht gestartet." else null
        menu.action(
            "Modell ändern",
            0,
            blocked,
            Runnable {
                loadSessionOptions(
                    null,
                    true,
                    project,
                    active!!.root!!,
                    BooleanSupplier { mergerTimeline == active })
            })
        menu.action(
            "MCPs ändern",
            0,
            blocked,
            Runnable {
                loadSessionOptions(
                    null,
                    false,
                    project,
                    active!!.root!!,
                    BooleanSupplier { mergerTimeline == active })
            })
    })
    mergerTimeline!!.schedule(0)
}
