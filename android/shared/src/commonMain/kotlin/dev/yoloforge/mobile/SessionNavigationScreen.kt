package dev.yoloforge.mobile

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

@Composable
fun SessionNavigationScreen(
    state: SessionFamilyNavigation,
    agentIcon: Painter,
    shellIcon: Painter,
    statusIcon: @Composable (NativeChildStatus) -> Painter,
    activity: @Composable () -> Unit,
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
                    Icon(agentIcon, null, Modifier.size(18.dp))
                    Text(
                        "${state.working}/${state.count}" + (title?.let { " · $it" } ?: ""),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            DropdownMenu(agents, { agents = false }) {
                DropdownMenuItem(
                    text = { Text(MAIN_SESSION_TITLE) },
                    onClick = {
                        agents = false
                        select(null)
                    },
                )
                state.children.forEach { child ->
                    val status = child.status
                    val color = Color(status.color)
                    val caption = "${child.title} · ${status.label}"
                    DropdownMenuItem(
                        text = {
                            Text(
                                caption,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                color = color,
                                modifier = Modifier.semantics { contentDescription = caption },
                            )
                        },
                        leadingIcon = {
                            if (child.working) activity()
                            else
                                Icon(
                                    statusIcon(status),
                                    status.label,
                                    Modifier.size(18.dp),
                                    tint = color,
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
                Icon(shellIcon, null, Modifier.size(18.dp))
                Text(state.shells.size.toString())
            }
            DropdownMenu(shells, { shells = false }) {
                state.shells.forEach { item ->
                    DropdownMenuItem(
                        text = {
                            Text(
                                state.shellLabel(item),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                        onClick = {
                            shells = false
                            shell(item.id)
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
