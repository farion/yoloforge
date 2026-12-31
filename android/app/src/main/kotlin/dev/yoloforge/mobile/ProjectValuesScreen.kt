package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

@Composable
internal fun ProjectValuesScreen(
    state: ProjectValuesState,
    add: (JSONObject, String) -> Unit,
    edit: (JSONObject, JSONObject, String) -> Unit,
    delete: (String) -> Unit,
    reload: () -> Unit,
) {
    when (state) {
        ProjectValuesState.Idle -> Unit
        ProjectValuesState.Loading -> CollectionMessage("Werte und Secrets werden geladen …")
        ProjectValuesState.Failed -> {
            CollectionMessage(stringResource(R.string.values_load_failed))
            CollectionAction("Neu laden", reload)
        }
        is ProjectValuesState.Ready -> {
            val entries =
                remember(state.data) {
                    val array = state.data.optJSONArray("entries")
                    (0 until (array?.length() ?: 0)).mapNotNull { array?.optJSONObject(it) }
                }
            Column {
                for (kind in listOf("value", "secret")) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            if (kind == "secret") "Secrets" else "Werte",
                            Modifier.weight(1f),
                            color = Color(FactoryStyle.TEXT),
                            fontSize = 16.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        IconButton(
                            onClick = { add(state.data, kind) },
                            modifier = Modifier.testTag("project-value-add-$kind"),
                        ) {
                            Icon(
                                painterResource(R.drawable.ic_plus),
                                "Hinzufügen",
                                tint = Color(FactoryStyle.TEXT),
                            )
                        }
                    }
                    ProjectValueCells(listOf("Key", "Wert", "Beschreibung"), true) {}
                    for (entry in entries.filter { it.optString("kind") == kind }) {
                        val key = entry.optString("key")
                        val shadow = entry.optBoolean("shadows_factory")
                        ProjectValueCells(
                            listOf(
                                key,
                                if (kind == "secret") "Gespeichert (verdeckt)"
                                else entry.optString("value"),
                                entry.optString("description"),
                            ),
                            false,
                            Modifier.testTag("project-value-$kind-$key"),
                            shadow,
                        ) {
                            IconButton(onClick = { edit(state.data, entry, kind) }) {
                                Icon(
                                    painterResource(R.drawable.ic_pencil_simple),
                                    "Bearbeiten",
                                    tint = Color(FactoryStyle.TEXT),
                                )
                            }
                            IconButton(onClick = { delete(key) }) {
                                Icon(
                                    painterResource(R.drawable.ic_trash),
                                    "Löschen",
                                    tint = Color(FactoryStyle.TEXT),
                                )
                            }
                        }
                        HorizontalDivider(color = Color(FactoryStyle.LINE))
                    }
                }
            }
        }
    }
}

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
            .background(if (heading) Color(FactoryStyle.INPUT) else Color.Transparent)
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for ((index, word) in words.withIndex()) {
            val tooltip =
                if (index == 0 && shadow)
                    InfoTooltip(word, "")
                        .section("Gültigkeit", "Überschreibt Factory-Eintrag")
                        .plainText()
                else word
            ActionHelp(tooltip, null, Modifier.weight(1f)) {
                Text(
                    word.replace('\n', ' ').replace('\r', ' '),
                    Modifier.padding(end = 8.dp).semantics {
                        if (index == 0 && shadow) stateDescription = "Überschreibt Factory-Eintrag"
                    },
                    color = Color(FactoryStyle.TEXT),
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
