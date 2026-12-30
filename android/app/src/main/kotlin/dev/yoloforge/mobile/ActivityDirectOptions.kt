package dev.yoloforge.mobile

import android.util.Log
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.DirectOptions
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.PromptDelivery.actions
import java.util.function.BooleanSupplier
import java.util.function.Consumer
import java.util.function.IntConsumer
import java.util.stream.Collectors
import org.json.JSONObject

internal fun MainActivity.loadDirectSession(
    id: String?,
    project: String?,
    agentActions: Consumer<LinearLayout?>?
) {
    try {
        val query = JSONObject().put("view", "intent").put("direct", id).put("project", project)
        viewQuery = query
        viewKey = ""
        conversationScreen(
            "OpenCode",
            Runnable { this.showSection() },
            find("projects", project),
            nextDirect = id
        )
        contentLoading("Der Chat wird gerade geladen.")
        val started = generation
        navigationRead(MainActivity.Work {
            try {
                val fresh = api().view(query)
                ui(Runnable ui@{
                    if (generation != started) return@ui
                    val previous = snapshot
                    setView(fresh)
                    updateSnapshotEvents(fresh.snapshot, previous)
                    val direct = find("directs", id)
                    if (direct != null) directSession(direct, agentActions)
                    else {
                        showSection()
                        toast(getString(R.string.project_agent_direct_gone))
                    }
                })
            } catch (failure: Exception) {
                ui(Runnable ui@{
                    if (generation == started) {
                        if (failure is Api.MissingChat && failure.id == id) {
                            showSection()
                            toast(getString(R.string.project_agent_direct_gone))
                            return@ui
                        }
                        loading(false)
                        toast("Chat konnte nicht geladen werden.")
                        button(
                            "Erneut versuchen",
                            Runnable { loadDirectSession(id, project, agentActions) })
                    }
                })
            }
        })
    } catch (failure: Exception) {
        toast("Chat konnte nicht geladen werden.")
    }
}

internal fun MainActivity.directRunnerPicker(live: ActivityConversation, direct: JSONObject) {
    val project = direct.optString("project_id")
    val path = "/v1/directs/" + live.directId + "/prompt"
    val started = generation
    contentLoading("Die Optionen für die Session werden gerade geladen.")
    navigationRead(MainActivity.Work {
        try {
            val client = api()
            val detail = client.request("GET", "/v1/projects/" + project, null)
            val factoryEngineer = DirectOptions.Companion.factoryEngineer(
                intentFlow(),
                direct.optBoolean("release_agent")
            )
            val release =
                if (direct.optBoolean("release_agent") && !factoryEngineer) client.request(
                    "GET",
                    "/v1/projects/" + project + "/releases",
                    null
                ) else null
            val options = DirectOptions.Companion.load(client, project)
            ui(Runnable ui@{
                if (generation != started || liveConversation != live) return@ui
                loading(false)
                if (!IntentFlow.directOpen(live.direct) || !live.direct!!.isNull("selection")) return@ui
                val choices: List<JSONObject>?
                if (factoryEngineer) choices = DirectOptions.Companion.factoryEngineerRunners()
                else choices =
                    DirectOptions.Companion.runners(intentFlow(), detail, release)
                if (choices.isEmpty()) {
                    val actions = live.startOptions()
                    val hint = "Kein geeigneter Runner verfügbar. Projektbindung und OpenCode des Runners prüfen."
                    collectionContent(actions, listOf(hint)) { IntentLiteralScreen(hint) }
                    collectionAction(actions, "Runner erneut prüfen", Runnable {
                        live.viewport.startPanel.removeView(actions)
                        directRunnerPicker(live, direct)
                    })
                } else renderDirectOptions(
                    live,
                    path,
                    choices,
                    IntentFlow.field(IntentFlow.child(detail, "setup"), "runner_id"),
                    options
                )
            })
        } catch (e: Exception) {
            Log.w("YoloForge", "Direct options failed", e)
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    toast("Session-Optionen konnten nicht geladen werden.")
                    val actions = live.startOptions()
                    collectionAction(actions, "Optionen erneut laden", Runnable {
                        live.viewport.startPanel.removeView(actions)
                        directRunnerPicker(live, direct)
                    })
                }
            })
        }
    })
}

internal fun MainActivity.renderDirectOptions(
    live: ActivityConversation,
    path: String,
    choices: List<JSONObject>,
    preferred: String,
    options: DirectOptions
) {
    val optionsPanel = live.startOptions()
    live.initialOptions = options
    val factoryEngineer = choices.size == 1
            && DirectOptions.Companion.FACTORY_EXECUTOR_ID == choices.get(0)!!.optString("id")
    var preferredRunner = 0
    for (i in choices.indices) if (preferred == choices.get(i)!!
            .optString("id")
    ) preferredRunner = i
    val fields = ChatStartOptionsView.Companion.create(
        optionsPanel,
        choices.stream().map<String> { r -> r!!.optString("name", "Runner") }
            .collect(Collectors.toList()),
        preferredRunner,
        factoryEngineer,
        options.models.stream().map<String> { it.label() }.collect(Collectors.toList()),
        live.initialModel,
        IntConsumer { position ->
            live.initialModel = position
            live.initialReasoning = ReasoningOptions.normalize(live.initialReasoning,
                options.variants(options.models[position].value()))
            live.refreshInitialReasoning()
            live.updateDirect(intentFlow())
        },
        Runnable { openSessionOptions(live, false) })
    live.initialOptionsView = fields
    live.refreshInitialReasoning()
    for (m in options.mcps) if (!m.required()) live.initialMcps.add(m.id())
    watchMcps(
        live.direct!!.optString("project_id"),
        BooleanSupplier { liveConversation == live && live.direct!!.isNull("selection") },
        Consumer { fresh ->
            val old: MutableSet<String> = HashSet<String>()
            for (m in options.mcps) if (!m.required()) old.add(m.id())
            val defaults = live.initialMcps.containsAll(old)
            options.mcps.clear()
            options.mcps.addAll(fresh!!.mcps)
            live.initialMcps.retainAll(fresh!!.mcps.stream().filter { m -> !m.required() }
                .map<String> { it.id() }.collect(Collectors.toSet()))
            if (defaults) for (m in fresh!!.mcps) if (!m.required() && !old.contains(m.id())) live.initialMcps.add(
                m.id()
            )
        })
    live.editor = sessionComposer(
        path, path,
        PromptSelection {
            options.selection(
                choices.get(fields.runnerIndex())!!.getString("id"),
                live.initialModel,
                live.initialMcps
            ).put("reasoning", live.initialReasoning)
        }, null
    )
    live.updateDirect(intentFlow())
}

internal fun ActivityConversation.refreshInitialReasoning() {
    val options = initialOptions ?: return
    val variants = options.variants(options.models[initialModel].value())
    val choices = ReasoningOptions.choices(variants)
    val index = choices.indexOfFirst { it.toString() == initialReasoning.toString() }.coerceAtLeast(0)
    initialOptionsView?.reasoning(choices.map { ReasoningOptions.label(it,owner.getString(R.string.reasoning_inherit),
        owner.getString(R.string.reasoning_model_default)) }, index, variants.isNotEmpty(),
        IntConsumer {
            initialReasoning = choices[it]
            updateDirect(owner.intentFlow())
        })
}
