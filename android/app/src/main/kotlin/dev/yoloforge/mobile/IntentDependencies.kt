package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.InputChip
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

@Composable
internal fun DependencyChips(selected: Map<String, String>, events: IntentComposerEvents) {
    if (selected.isEmpty()) return
    LazyRow {
        items(selected.keys.toList(), key = { it }) { id ->
            InputChip(
                selected = true,
                onClick = { events.removeDependency(id) },
                label = { Text("${selected[id]} ×") },
            )
        }
    }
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
            var search by remember { mutableStateOf("") }
            var selected by remember { mutableStateOf(initial) }
            Surface {
                Column(Modifier.padding(16.dp)) {
                    OutlinedTextField(
                        search,
                        { search = it },
                        label = { Text("Abhängigkeiten suchen") },
                        singleLine = true,
                    )
                    LazyColumn(Modifier.heightIn(max = 360.dp)) {
                        items(
                            rows.filter {
                                it.optString("key").contains(search, true) ||
                                    it.optString("title").contains(search, true)
                            },
                            key = { it.getString("id") },
                        ) { row ->
                            val id = row.getString("id")
                            val checked = id in selected
                            val blocked = row.optBoolean("cycle")
                            val state =
                                when {
                                    id == intent -> "Selbstbezug"
                                    blocked -> "Zyklische Abhängigkeit"
                                    else -> IntentFlow.state(row).label(true)
                                }
                            Row(
                                Modifier.toggleable(checked, enabled = !blocked) {
                                        selected = if (it) selected + id else selected - id
                                    }
                                    .padding(vertical = 8.dp)
                            ) {
                                Checkbox(checked, null, enabled = !blocked)
                                Text("${row.optString("key")} · ${row.optString("title")} · $state")
                            }
                        }
                    }
                    Row {
                        TextButton(onClick = { dismiss() }) { Text("Abbrechen") }
                        TextButton(
                            onClick = {
                                if (completion.claim()) {
                                    save(selected)
                                    dismiss()
                                }
                            }
                        ) {
                            Text("Übernehmen")
                        }
                    }
                }
            }
        }
    }
}
