package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.unit.dp

data class DependencyOption(val id: String, val label: String, val blocked: Boolean = false)

@Composable
fun DependencyChipsScreen(selected: Map<String, String>, remove: (String) -> Unit) {
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(selected.keys.toList(), key = { it }) { id ->
            InputChip(
                selected = true,
                onClick = { remove(id) },
                label = { Text("${selected[id]} ×", Modifier.padding(vertical = 7.dp)) },
                shape = RoundedCornerShape(24.dp),
            )
        }
    }
}

@Composable
fun DependencyPickerScreen(
    rows: List<DependencyOption>,
    initial: List<String>,
    searchIcon: Painter,
    save: (List<String>) -> Unit,
    close: () -> Unit,
) {
    var search by remember { mutableStateOf("") }
    var selected by remember { mutableStateOf(initial) }
    Surface {
        Column(Modifier.padding(16.dp)) {
            OutlinedTextField(
                search,
                { search = it },
                label = { Text("Abhängigkeiten suchen") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                leadingIcon = { Icon(searchIcon, null) },
            )
            LazyColumn(Modifier.heightIn(max = 360.dp)) {
                items(rows.filter { it.label.contains(search, true) }, key = { it.id }) { row ->
                    val checked = row.id in selected
                    Row(
                        Modifier.fillMaxWidth()
                            .toggleable(checked, enabled = !row.blocked) {
                                selected = if (it) selected + row.id else selected - row.id
                            }
                            .padding(vertical = 8.dp)
                    ) {
                        Checkbox(checked, null, enabled = !row.blocked)
                        Text(row.label)
                    }
                }
            }
            Row {
                TextButton(onClick = close) { Text("Abbrechen") }
                TextButton(onClick = { save(selected) }) { Text("Übernehmen") }
            }
        }
    }
}

@Composable
fun DependencyDetailsScreen(
    rows: List<DependencyOption>,
    editable: Boolean,
    open: (String) -> Unit,
    edit: () -> Unit,
    close: () -> Unit,
) {
    Surface {
        Column(Modifier.padding(16.dp)) {
            Text("Abhängigkeiten")
            LazyColumn(Modifier.heightIn(max = 360.dp)) {
                if (rows.isEmpty()) item { Text("Keine") }
                items(rows, key = { it.id }) { row ->
                    TextButton(modifier = Modifier.fillMaxWidth(), onClick = { open(row.id) }) {
                        Text(row.label)
                    }
                }
            }
            if (!editable)
                Text(
                    "Abhängigkeiten können nur vor Implementierungsbeginn und ohne laufende Bearbeitung geändert werden."
                )
            TextButton(enabled = editable, onClick = edit) { Text("Bearbeiten") }
            TextButton(onClick = close) { Text("Schließen") }
        }
    }
}
