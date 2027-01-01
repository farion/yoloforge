package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Neutral reference-pill surface from desktop design::ticket_pill, not a status fill. */
const val NAVIGATION_COUNT_FILL: Int = 0xff2a2f38.toInt()

@Composable
fun NavigationActionScreen(
    label: String,
    icon: Painter,
    reason: String?,
    checked: Boolean? = null,
    action: () -> Unit,
) {
    ActionHelp(label, reason) {
        val content: @Composable () -> Unit = {
            Icon(
                icon,
                label,
                Modifier.size(20.dp).alpha(if (reason == null) 1f else .5f),
                tint = Color(if (checked == true) FactoryColors.BLUE else FactoryColors.TEXT),
            )
        }
        if (checked != null)
            IconToggleButton(
                checked = checked,
                onCheckedChange = { action() },
                enabled = reason == null,
                content = content,
            )
        else
            IconButton(
                onClick = action,
                enabled = reason == null,
                modifier = Modifier.semantics { stateDescription = reason.orEmpty() },
            ) {
                content()
            }
    }
}

@Composable
fun NavigationRowScreen(
    title: String,
    icon: Painter,
    isSelected: Boolean,
    blocked: String?,
    count: Int,
    indicator: Painter?,
    indicatorColor: Int,
    hint: String,
    working: Boolean,
    addLabel: String?,
    addBlocked: String?,
    rotation: @Composable (Boolean) -> Float,
    open: () -> Unit,
    add: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(
                if (isSelected) Color(FactoryColors.SELECTED) else Color.Transparent,
                RoundedCornerShape(4.dp),
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Allocate row slots outside TooltipBox so its anchor cannot consume the action's width.
        Box(Modifier.weight(1f)) {
            ActionHelp(hint.ifEmpty { title }, blocked) {
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 44.dp)
                        .padding(end = 14.dp)
                        .clickable(enabled = blocked == null, onClick = open)
                        .semantics {
                            contentDescription = title
                            selected = isSelected
                            stateDescription = blocked ?: hint
                        },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        Modifier.width(3.dp)
                            .height(24.dp)
                            .background(
                                if (isSelected) Color(FactoryColors.BLUE) else Color.Transparent
                            )
                    )
                    Icon(
                        icon,
                        null,
                        Modifier.padding(horizontal = 10.dp)
                            .size(19.dp)
                            .rotate(rotation(working && indicator == null)),
                        tint =
                            Color(
                                if (working && indicator == null) FactoryColors.BLUE
                                else if (isSelected) FactoryColors.TEXT else FactoryColors.MUTED
                            ),
                    )
                    Text(
                        title,
                        Modifier.weight(1f),
                        color = Color(if (isSelected) FactoryColors.TEXT else FactoryColors.MUTED),
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (indicator != null)
                        Icon(
                            indicator,
                            hint,
                            Modifier.padding(start = 6.dp).size(18.dp).rotate(rotation(working)),
                            tint = Color(indicatorColor),
                        )
                    if (count > 0)
                        Box(
                            Modifier.padding(start = 6.dp)
                                .height(22.dp)
                                .widthIn(min = 24.dp)
                                .testTag("navigation-count")
                                .background(Color(NAVIGATION_COUNT_FILL), RoundedCornerShape(11.dp))
                                .padding(horizontal = 7.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                count.toString(),
                                color = Color.White,
                                fontSize = 14.sp,
                                lineHeight = 16.sp,
                                maxLines = 1,
                            )
                        }
                }
            }
        }
        addLabel?.let { label ->
            Box(Modifier.padding(end = 5.dp).width(88.dp)) {
                ActionHelp(label, addBlocked) {
                    Button(
                        onClick = add,
                        enabled = addBlocked == null,
                        colors =
                            ButtonDefaults.buttonColors(
                                containerColor = Color(FactoryColors.PRIMARY),
                                contentColor = Color(FactoryColors.TEXT),
                            ),
                        shape = FactoryControlShape,
                        contentPadding = PaddingValues(horizontal = 4.dp),
                        modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
                    ) {
                        Text(label, maxLines = 1)
                    }
                }
            }
        }
    }
}

data class NavigationAgentItem<I>(val label: String, val icon: I, val working: Boolean = false)

@Composable
fun <I> AgentNavigationScreen(
    agents: List<NavigationAgentItem<I>>,
    blocked: String?,
    painter: @Composable (I) -> Painter,
    pulse: @Composable (Boolean) -> Float,
    open: (Int) -> Unit,
) {
    Row(Modifier.fillMaxWidth()) {
        for ((index, agent) in agents.withIndex()) ActionHelp(
            agent.label,
            blocked,
            Modifier.weight(1f),
        ) {
            IconButton(
                onClick = { open(index) },
                enabled = blocked == null,
                modifier =
                    Modifier.semantics {
                        stateDescription = blocked ?: if (agent.working) "Arbeitet" else "Bereit"
                    },
            ) {
                Icon(
                    painter(agent.icon),
                    agent.label,
                    Modifier.size(18.dp).alpha(pulse(agent.working)),
                    tint = Color(if (agent.working) FactoryColors.BLUE else FactoryColors.TEXT),
                )
            }
        }
    }
}

@Composable
fun AgentCardScreen(
    title: String,
    description: String,
    icon: Painter,
    working: Boolean,
    pulse: Float,
    steerable: String?,
    keyboard: @Composable () -> Painter,
    error: String,
    open: () -> Unit,
    surface: Modifier,
    status: @Composable (Modifier) -> Unit,
) {
    Column(
        Modifier.fillMaxWidth()
            .padding(bottom = 10.dp)
            .then(surface)
            .clickable(onClick = open)
            .padding(12.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                icon,
                null,
                Modifier.padding(end = 8.dp).size(18.dp).alpha(pulse),
                tint = Color(if (working) FactoryColors.BLUE else FactoryColors.TEXT),
            )
            Text(
                title,
                Modifier.weight(1f),
                color = Color(FactoryColors.TEXT),
                fontSize = 18.sp,
                fontWeight = androidx.compose.ui.text.font.FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            steerable?.let {
                ActionHelp(it, null) {
                    Icon(
                        keyboard(),
                        it,
                        Modifier.padding(start = 8.dp).size(18.dp),
                        tint = Color(FactoryColors.TEXT),
                    )
                }
            }
        }
        status(Modifier.padding(top = 4.dp))
        Text(
            description,
            Modifier.padding(top = 4.dp),
            color = Color(FactoryColors.MUTED),
            fontSize = 14.sp,
        )
        if (error.isNotEmpty()) Text(error, color = Color(FactoryColors.RED), fontSize = 14.sp)
    }
}
