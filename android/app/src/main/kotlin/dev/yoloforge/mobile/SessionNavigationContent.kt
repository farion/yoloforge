package dev.yoloforge.mobile

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

internal fun nativeChildStatus(status: String) =
    when (status) {
        "working" -> Triple("Arbeitet", FactoryStyle.BLUE, R.drawable.ic_clock)
        "needs_input" ->
            Triple("Antwort benötigt", FactoryStyle.PURPLE, R.drawable.ic_chat_circle_text)
        "succeeded" -> Triple("Abgeschlossen", FactoryStyle.GREEN, R.drawable.ic_check_circle)
        "failed" -> Triple("Fehlgeschlagen", FactoryStyle.RED, R.drawable.ic_warning_circle)
        "interrupted" -> Triple("Unterbrochen", FactoryStyle.MUTED, R.drawable.ic_pause_circle)
        "idle" -> Triple("Fertig", FactoryStyle.GREEN, R.drawable.ic_clock)
        "removed" -> Triple("Native Session entfernt", FactoryStyle.MUTED, R.drawable.ic_cpu)
        else -> Triple("Archiviert", FactoryStyle.MUTED, R.drawable.ic_cpu)
    }

@Composable
internal fun SessionNavigationContent(
    state: SessionFamilyNavigation,
    select: (String?) -> Unit,
    shell: (String) -> Unit,
    more: () -> Unit,
) {
    var agents by remember { mutableStateOf(false) }
    var shells by remember { mutableStateOf(false) }
    Row(
        Modifier.testTag("session-navigation"),
        horizontalArrangement = Arrangement.End,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f, fill = false)) {
            val title = state.selectedChild?.title
            ActionHelp(title ?: "Subagents", null) {
                TextButton(
                    onClick = { agents = true },
                    contentPadding = PaddingValues(4.dp),
                    modifier =
                        Modifier.widthIn(max = 220.dp)
                            .testTag("session-navigation-agents")
                            .semantics {
                                contentDescription =
                                    "Subagents ${state.working}/${state.count}" +
                                        (title?.let { " · $it" } ?: "")
                            },
                ) {
                    Icon(painterResource(R.drawable.ic_robot), null, Modifier.size(18.dp))
                    Text(
                        "${state.working}/${state.count}" + (title?.let { " · $it" } ?: ""),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            DropdownMenu(agents, { agents = false }) {
                DropdownMenuItem(
                    text = { Text("Hauptsession") },
                    onClick = {
                        agents = false
                        select(null)
                    },
                )
                state.children.forEach { child ->
                    val (label, color, icon) = nativeChildStatus(child.status)
                    DropdownMenuItem(
                        text = {
                            Text(
                                "${child.title} · $label",
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                color = Color(color),
                                modifier =
                                    Modifier.semantics {
                                        contentDescription = "${child.title} · $label"
                                    },
                            )
                        },
                        leadingIcon = {
                            if (child.working) TranscriptDisclosureActivity()
                            else
                                Icon(
                                    painterResource(icon),
                                    label,
                                    Modifier.size(18.dp),
                                    tint = Color(color),
                                )
                        },
                        onClick = {
                            agents = false
                            select(child.id)
                        },
                    )
                }
                if (state.next != null)
                    DropdownMenuItem(text = { Text("Weitere laden") }, onClick = more)
            }
        }
        Spacer(Modifier.width(12.dp))
        Box {
            TextButton(
                onClick = { shells = true },
                contentPadding = PaddingValues(4.dp),
                modifier =
                    Modifier.testTag("session-navigation-shells").semantics {
                        contentDescription = "Shells ${state.shells.size}"
                    },
            ) {
                Icon(painterResource(R.drawable.ic_terminal_window), null, Modifier.size(18.dp))
                Text(state.shells.size.toString())
            }
            DropdownMenu(shells, { shells = false }) {
                state.shells.forEach { item ->
                    val origin =
                        state.children.firstOrNull { it.id == item.optString("session_id") }?.title
                            ?: "Hauptsession"
                    DropdownMenuItem(
                        text = {
                            Text(
                                "$origin · ${item.optString("command")}",
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                        onClick = {
                            shells = false
                            shell(item.optString("id"))
                        },
                    )
                }
                if (state.shells.isEmpty())
                    DropdownMenuItem(
                        text = { Text("Keine laufenden Shells") },
                        onClick = {},
                        enabled = false,
                    )
            }
        }
    }
}
