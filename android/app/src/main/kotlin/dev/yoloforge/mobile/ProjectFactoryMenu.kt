package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp

internal data class ProjectFactoryMenuState(
    val hasProject: Boolean = false,
    val paused: Boolean = false,
    val online: Boolean = false,
) {
    val blocked: String?
        get() =
            when {
                !hasProject -> "Wähle zuerst ein Projekt aus."
                !online -> "Keine Verbindung zur Factory."
                else -> null
            }

    val pauseLabel: String
        get() = if (paused) "Projekt fortsetzen" else "Projekt pausieren"

    companion object {
        const val PAUSE_HELP =
            "Pausiert die Intent-Verarbeitung und blockiert neue Releases. Laufende Prozesse werden nicht gestoppt."
    }
}

internal class ProjectFactoryMenuView(context: Context) : AbstractComposeView(context) {
    var state by mutableStateOf(ProjectFactoryMenuState())
    var beforeOpen: () -> Boolean = { true }
    var pause: () -> Unit = {}
    var usage: () -> Unit = {}

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme {
            ProjectFactoryMenuScreen(
                state,
                { beforeOpen() },
                { if (state.blocked == null) pause() },
                { if (state.blocked == null) usage() },
            )
        }
    }
}

/** Opening/dismissing the menu never mutates the project or loads its usage. */
@Composable
internal fun ProjectFactoryMenuScreen(
    state: ProjectFactoryMenuState,
    beforeOpen: () -> Boolean,
    pause: () -> Unit,
    usage: () -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        ActionHelp("Factory-Menü", null) {
            IconButton(onClick = { if (beforeOpen()) expanded = true }) {
                Icon(
                    painterResource(R.drawable.ic_dots_three),
                    "Factory-Menü",
                    Modifier.size(20.dp),
                    tint = Color(FactoryStyle.TEXT),
                )
            }
        }
        DropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false },
            modifier = Modifier.widthIn(min = 240.dp),
        ) {
            ActionHelp(ProjectFactoryMenuState.PAUSE_HELP, state.blocked) {
                DropdownMenuItem(
                    text = { Text(state.pauseLabel) },
                    leadingIcon = {
                        Icon(
                            painterResource(
                                if (state.paused) R.drawable.ic_play else R.drawable.ic_pause
                            ),
                            null,
                        )
                    },
                    modifier =
                        Modifier.semantics {
                            contentDescription = state.pauseLabel
                            stateDescription = state.blocked ?: ProjectFactoryMenuState.PAUSE_HELP
                        },
                    enabled = state.blocked == null,
                    onClick = {
                        if (state.blocked == null) {
                            expanded = false
                            pause()
                        }
                    },
                )
            }
            ActionHelp("Verbrauch", state.blocked) {
                DropdownMenuItem(
                    text = { Text("Verbrauch") },
                    leadingIcon = { Icon(painterResource(R.drawable.ic_chart_line), null) },
                    modifier =
                        Modifier.semantics {
                            contentDescription = "Verbrauch"
                            stateDescription = state.blocked.orEmpty()
                        },
                    enabled = state.blocked == null,
                    onClick = {
                        if (state.blocked == null) {
                            expanded = false
                            usage()
                        }
                    },
                )
            }
        }
    }
}
