package dev.yoloforge.mobile

import android.net.Uri
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.McpObservation.watch
import dev.yoloforge.mobile.ModelLabels.sameSelection
import org.json.JSONArray
import org.json.JSONObject

internal fun MainActivity.chooseIntentOptions(model: Boolean) {
    val started = generation
    val project = (if (editTicket == null) projectId else editTicket!!.optString("project_id"))!!
    val ticketId = if (editTicket == null) null else editTicket!!.optString("id")
    background {
        val choices = if (model) DirectOptions.load(api(), project) else DirectOptions()
        val settings =
            if (ticketId == null || composeOptionsChanged) null
            else api().optionalObject("/v1/tasks/" + ticketId + "/settings")
        ui {
            if (generation != started || !composing) return@ui
            if (!composeOptionsChanged && settings != null) {
                composeModel =
                    IntentFlow.child(settings, "models")!!.optJSONObject("implementer_override")
                composeReasoning =
                    settings
                        .optJSONObject("models")
                        ?.optJSONObject("reasoning")
                        ?.optJSONObject("override") ?: ReasoningOptions.inherit()
                composeMcps = settings.optJSONArray("local_mcps")
            }
            if (model) {
                val models: MutableList<DirectOptions.Model> =
                    ArrayList<DirectOptions.Model>(choices.models)
                var selected = 0
                if (composeModel != null) {
                    selected = -1
                    for (i in 1..<models.size) if (sameSelection(composeModel, models.get(i).value))
                        selected = i
                    if (selected < 0) {
                        models.add(
                            DirectOptions.Model(
                                intentModel(composeModel, "access_id"),
                                composeModel,
                            )
                        )
                        selected = models.size - 1
                    }
                }
                ModelOptionsDialog(
                        this,
                        "Modell",
                        choices,
                        models,
                        selected,
                        composeReasoning,
                        null,
                        { which, reasoning ->
                            composeModel = models.get(which).value
                            composeReasoning = reasoning
                            composeOptionsChanged = true
                            persistIntentDraft()
                        },
                    )
                    .show()
            } else {
                val selected: MutableSet<String> = LinkedHashSet<String>()
                if (composeMcps != null)
                    for (i in 0..<composeMcps!!.length()) selected.add(composeMcps!!.optString(i))
                for (m in choices.mcps) if (
                    m.required || composeMcps == null || IntentFlow.contains(composeMcps, m.id)
                )
                    selected.add(m.id)
                val picker =
                    McpPickerDialog(
                        this,
                        "MCPs",
                        choices.mcps,
                        selected,
                        null,
                        choose@{ chosen ->
                            composeMcps = JSONArray(chosen)
                            composeOptionsChanged = true
                            persistIntentDraft()
                        },
                    )
                picker.show()
                watchMcps(
                    project,
                    { picker.isShowing() },
                    { fresh -> picker.replaceChoices(fresh.mcps, composeMcps == null) },
                )
            }
        }
    }
}

/** One read at a time; stop when the owning screen/dialog closes. */
internal fun MainActivity.watchMcps(
    project: String,
    active: () -> Boolean,
    receive: (DirectOptions) -> Unit,
) {
    val started = generation
    watch(
        this,
        project,
        { generation == started && active() },
        { online },
        McpObservation.Client { api() },
        receive,
    )
}

internal fun MainActivity.intentRunnerLabel(id: String): String {
    if (id.isEmpty()) return "Auto Runner"
    return intentFlow().runnerName(id) ?: "Nicht verfügbar"
}

internal fun MainActivity.chooseIntentRunner() {
    val runners: MutableList<JSONObject> =
        records(if (snapshot == null) null else snapshot!!.optJSONArray("runners"))
    runners.sortWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.optString("name", "Runner") })
    val ids: MutableList<String> = ArrayList<String>(mutableListOf<String>(""))
    val labels: MutableList<String> = ArrayList<String>(mutableListOf<String>("Auto Runner"))
    for (runner in runners) {
        val id = IntentFlow.field(runner, "id")
        if (
            id.isEmpty() ||
                runner.optBoolean("removed") ||
                IntentFlow.contains(runner.optJSONArray("capabilities"), "factory-merger-worker-v1")
        )
            continue
        ids.add(id)
        labels.add(runner.optString("name", "Runner"))
    }
    ChoicePickerDialog(
            this,
            "Runner wählen",
            labels,
            ids.indexOf(composeRunner),
            true,
            null,
            { which ->
                composeRunner = ids.get(which)
                persistIntentDraft()
            },
        )
        .show()
}

internal fun MainActivity.updateIntentAttachments() {
    if (prompt != null) prompt!!.refreshAttachments()
}

internal fun MainActivity.pickSessionAttachment(editor: SessionEditor) {
    documents.pickSessionAttachment(editor)
}

internal fun MainActivity.appendAttachment(
    uri: Uri,
    pictures: MutableList<JSONObject>,
    files: MutableList<JSONObject>,
) {
    documents.appendAttachment(uri, pictures, files)
}

internal fun MainActivity.appendImage(uri: Uri, images: MutableList<JSONObject>) {
    documents.appendImage(uri, images)
}
