package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class PhasePill(
    val text: String = "",
    val color: Int = FactoryStyle.MUTED,
    val icon: Int = 0,
    val visible: Boolean = false,
    val intentState: IntentState? = null,
    val stateSince: Long = 0,
    val runner: RunnerPresentation = RunnerPresentation(),
)

/** Observable presentation, not an unattached native widget used as a state container. */
internal class PhaseStatusState {
    var value by mutableStateOf(PhasePill())
        private set

    fun show(
        text: String,
        color: Int,
        icon: Int = FactoryStyle.labeledStatusIcon(text, color),
        runner: RunnerPresentation = RunnerPresentation(),
    ) {
        value = PhasePill(text, color, icon, true, runner = runner)
    }

    fun hide() {
        value = value.copy(visible = false)
    }

    fun showIntent(text: String, ticket: org.json.JSONObject, runner: RunnerPresentation) {
        val color = IntentFlow.intentColor(ticket)
        value =
            PhasePill(
                text,
                color,
                FactoryStyle.labeledStatusIcon(text, color),
                true,
                IntentFlow.state(ticket),
                ticket.optLong("state_changed_unix_ms"),
                runner,
            )
    }
}

@Composable
internal fun PhaseSelectorScreen(
    entries: List<PhaseSelectorView.Entry>,
    pill: PhasePill,
    open: () -> Unit,
    positioned: (Rect) -> Unit = {},
) {
    val selected = entries.firstOrNull { it.selected } ?: entries.firstOrNull()
    Row(
        Modifier.fillMaxWidth()
            .testTag("phase-strip")
            .background(Color(FactoryStyle.SHELL))
            .padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            // Keep the touch target generous without stretching the visible surface.
            if (selected != null)
                Box(
                    modifier =
                        Modifier.fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .testTag("phase-selector")
                            .clickable(role = Role.Button, onClick = open)
                            .semantics {
                                contentDescription = "Ansicht auswählen: ${selected.title}"
                            },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Row(
                        Modifier.fillMaxWidth()
                            .testTag("phase-selector-surface")
                            .onGloballyPositioned { positioned(it.boundsInRoot()) }
                            .background(Color(FactoryStyle.CELL), RoundedCornerShape(4.dp))
                            .padding(horizontal = 12.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (selected.icon != 0)
                            Icon(
                                painterResource(selected.icon),
                                null,
                                Modifier.padding(end = 6.dp).size(18.dp).testTag("phase-icon"),
                                tint = Color(selected.color),
                            )
                        Text(
                            selected.title,
                            Modifier.weight(1f),
                            color = Color(FactoryStyle.TEXT),
                            fontSize = 14.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Icon(
                            painterResource(R.drawable.ic_caret_down),
                            null,
                            Modifier.size(18.dp).testTag("phase-caret"),
                            tint = Color(FactoryStyle.MUTED),
                        )
                    }
                }
        }
        Box(
            Modifier.weight(1f).padding(start = 8.dp).testTag("phase-status-slot"),
            contentAlignment = Alignment.CenterEnd,
        ) {
            if (pill.visible)
                ComposeStatusPill(
                    pill.text,
                    intentWaitColor(pill.intentState, pill.stateSince, pill.color),
                    Modifier.fillMaxWidth().testTag("phase-pill"),
                    icon = pill.icon,
                    offline = pill.runner.offline(),
                )
        }
    }
}
