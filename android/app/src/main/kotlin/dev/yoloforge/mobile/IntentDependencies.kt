package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.painterResource
import org.json.JSONObject

@Composable
internal fun DependencyChips(selected: Map<String, String>, events: IntentComposerEvents) {
    if (selected.isEmpty()) return
    DependencyChipsScreen(selected, events::removeDependency)
}

internal fun MainActivity.loadDependencies(open: Boolean) {
    val started = generation
    val id = editTicket?.optString("id")
    val project = editTicket?.optString("project_id") ?: projectId ?: return
    val path = "/v1/projects/$project/dependencies" + (id?.let { "?intent=$it" } ?: "")
    background {
        val result = runCatching { IntentFlow.records(api().array(path)) }
        ui {
            if (started != generation || !composing) return@ui
            dependencyChoices =
                result.getOrElse {
                    if (open) toast("Abhängigkeiten konnten nicht geladen werden: ${it.message}")
                    return@ui
                }
            refreshIntentComposerOptions()
            if (open)
                DependencyPicker(this, dependencyChoices, id, composeDependencies.orEmpty()) {
                        composeDependencies = it
                        persistIntentDraft()
                    }
                    .show()
        }
    }
}

private class DependencyPicker(
    owner: MainActivity,
    rows: List<JSONObject>,
    intent: String?,
    initial: List<String>,
    save: (List<String>) -> Unit,
) : OptionPickerDialog(owner) {
    init {
        content {
            DependencyPickerScreen(
                rows.map { row ->
                    val id = row.getString("id")
                    val blocked = row.optBoolean("cycle")
                    val state =
                        when {
                            id == intent -> "Selbstbezug"
                            blocked -> "Zyklische Abhängigkeit"
                            else -> IntentFlow.state(row).label(true)
                        }
                    DependencyOption(
                        id,
                        "${row.optString("key")} · ${row.optString("title")} · $state",
                        blocked,
                    )
                },
                initial,
                painterResource(R.drawable.ic_magnifying_glass),
                save = {
                    if (completion.claim()) {
                        save(it)
                        dismiss()
                    }
                },
                close = ::dismiss,
            )
        }
    }
}
