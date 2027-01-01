package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp

@Composable
internal fun IntentComposerActions(
    options: IntentComposerOptions,
    mode: IntentSubmitMode,
    queued: Boolean,
    deleteVisible: Boolean,
    deleteBlocked: String?,
    events: IntentComposerEvents,
    selectMode: (IntentSubmitMode) -> Unit,
) {
    var advanced by remember { mutableStateOf(false) }
    var modes by remember { mutableStateOf(false) }
    Row(
        Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box {
            IconButton(onClick = { advanced = true }) {
                Icon(painterResource(R.drawable.ic_sliders_horizontal), "Erweiterte Optionen")
            }
            DropdownMenu(advanced, onDismissRequest = { advanced = false }) {
                DropdownMenuItem(
                    text = { Text("Modell") },
                    onClick = {
                        advanced = false
                        events.chooseModel()
                    },
                )
                DropdownMenuItem(
                    text = { Text("Abhängigkeiten") },
                    onClick = {
                        advanced = false
                        events.chooseDependencies()
                    },
                )
                DropdownMenuItem(
                    text = { Text("MCPs") },
                    onClick = {
                        advanced = false
                        events.chooseMcps()
                    },
                )
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.grill_me)) },
                    trailingIcon = { Checkbox(options.grillMe, onCheckedChange = null) },
                    onClick = {
                        advanced = false
                        events.toggleGrillMe()
                    },
                )
                if (options.runnerSelectable) {
                    DropdownMenuItem(
                        text = { Text("Runner: ${options.runnerLabel}") },
                        onClick = {
                            advanced = false
                            events.chooseRunner()
                        },
                    )
                }
                DropdownMenuItem(
                    text = { Text("Projektwissen hinzufügen") },
                    trailingIcon = { Checkbox(options.projectKnowledge, onCheckedChange = null) },
                    onClick = {
                        advanced = false
                        events.toggleProjectKnowledge()
                    },
                )
            }
        }
        IconButton(onClick = events::pickAttachment) {
            Icon(painterResource(R.drawable.ic_paperclip), "Bilder und Dateien hinzufügen")
        }
        if (deleteVisible) {
            IconButton(
                onClick = events::deleteDraft,
                enabled = deleteBlocked == null,
                modifier = Modifier.semantics { stateDescription = deleteBlocked.orEmpty() },
            ) {
                Icon(painterResource(R.drawable.ic_trash), "Intent löschen")
            }
        }
        Spacer(Modifier.weight(1f))
        if (!queued) {
            Box {
                TextButton(
                    onClick = { modes = true },
                    modifier = Modifier.semantics { contentDescription = "Einreichmodus wählen" },
                ) {
                    Text("Modus")
                    Icon(painterResource(R.drawable.ic_caret_down), null, Modifier.size(16.dp))
                }
                DropdownMenu(modes, onDismissRequest = { modes = false }) {
                    for (choice in IntentSubmitMode.OPTIONS) {
                        DropdownMenuItem(
                            text = { Text(choice.label) },
                            trailingIcon = {
                                if (choice == mode)
                                    Icon(
                                        painterResource(R.drawable.ic_check_circle),
                                        null,
                                        Modifier.size(16.dp),
                                    )
                            },
                            onClick = {
                                modes = false
                                selectMode(choice)
                            },
                        )
                    }
                }
            }
        }
        Button(
            onClick = { events.submit(mode) },
            enabled = !options.preparingAttachments,
            shape = FactoryControlShape,
        ) {
            Text(mode.label)
        }
    }
}
