package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

enum class ProjectValueIcon {
    ADD,
    EDIT,
    DELETE,
}

@Composable
fun ProjectValuesScreen(
    state: ProjectValuesState,
    loadFailed: String,
    painter: @Composable (ProjectValueIcon) -> Painter,
    add: (ProjectValueGrants, ProjectValueKind) -> Unit,
    edit: (ProjectValueGrants, ProjectValueEntry) -> Unit,
    delete: (String) -> Unit,
    reload: () -> Unit,
) {
    when (state) {
        ProjectValuesState.Idle -> Unit
        ProjectValuesState.Loading -> ValuesMessage("Werte und Secrets werden geladen …")
        ProjectValuesState.Failed -> {
            ValuesMessage(loadFailed)
            Button(
                onClick = reload,
                shape = FactoryControlShape,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("Neu laden")
            }
        }
        is ProjectValuesState.Ready -> {
            Column {
                for (kind in ProjectValueKind.entries) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            kind.section,
                            Modifier.weight(1f),
                            color = Color(FactoryColors.TEXT),
                            fontSize = 16.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        ValueAction(
                            painter(ProjectValueIcon.ADD),
                            "Hinzufügen",
                            Modifier.testTag("project-value-add-${kind.wireName}"),
                            onClick = { add(state.data.catalog, kind) },
                        )
                    }
                    ProjectValueCells(listOf("Key", "Wert", "Beschreibung"), true) {}
                    for (entry in state.data.entries) {
                        if (entry.kind != kind) continue
                        val key = entry.key
                        ProjectValueCells(
                            listOf(
                                key,
                                if (kind == ProjectValueKind.SECRET) "Gespeichert (verdeckt)"
                                else entry.value,
                                entry.description,
                            ),
                            false,
                            Modifier.testTag("project-value-${kind.wireName}-$key"),
                            entry.shadowsFactory,
                        ) {
                            ValueAction(painter(ProjectValueIcon.EDIT), "Bearbeiten") {
                                edit(state.data.catalog, entry)
                            }
                            ValueAction(painter(ProjectValueIcon.DELETE), "Löschen") { delete(key) }
                        }
                        HorizontalDivider(color = Color(FactoryColors.LINE))
                    }
                }
            }
        }
    }
}

@Composable
private fun ValueAction(
    icon: Painter,
    description: String,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    IconButton(onClick = onClick, modifier = modifier) {
        Icon(icon, description, tint = Color(FactoryColors.TEXT))
    }
}

@Composable
private fun ValuesMessage(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 24.dp),
        color = Color(FactoryColors.MUTED),
    )
}

private const val shadowDescription = "Überschreibt Factory-Eintrag"

@Composable
private fun ProjectValueCells(
    words: List<String>,
    heading: Boolean,
    modifier: Modifier = Modifier,
    shadow: Boolean = false,
    actions: @Composable () -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .background(if (heading) Color(FactoryColors.INPUT) else Color.Transparent)
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for ((index, word) in words.withIndex()) {
            val tooltip =
                if (index == 0 && shadow) "$word\n\nGültigkeit\n$shadowDescription" else word
            ActionHelp(tooltip, null, Modifier.weight(1f)) {
                Text(
                    word.replace('\n', ' ').replace('\r', ' '),
                    Modifier.padding(end = 8.dp).semantics {
                        if (index == 0 && shadow) stateDescription = shadowDescription
                    },
                    color = Color(FactoryColors.TEXT),
                    fontSize = if (heading) 13.sp else 14.sp,
                    fontWeight = if (heading) FontWeight.Bold else FontWeight.Normal,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Row(
            Modifier.width(96.dp).then(if (heading) Modifier.height(32.dp) else Modifier),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            actions()
        }
    }
}
