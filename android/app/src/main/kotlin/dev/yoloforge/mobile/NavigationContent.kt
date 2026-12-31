package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class NavigationItem(
    val title: String,
    val icon: Int,
    val selected: Boolean = false,
    val blocked: String? = null,
    val count: Int = 0,
    val countColor: Int = FactoryStyle.MUTED,
    val indicator: Int = 0,
    val indicatorColor: Int = FactoryStyle.MUTED,
    val hint: String = "",
    val working: Boolean = false,
    val addLabel: String? = null,
    val addBlocked: String? = null,
)

/** Neutral reference-pill surface from desktop design::ticket_pill, not a status fill. */
internal const val NAVIGATION_COUNT_FILL: Int = 0xff2a2f38.toInt()

internal fun NavigationItem.withReleaseActivity(
    running: Boolean,
    blocked: String?,
): NavigationItem =
    copy(
        icon = R.drawable.ic_package,
        indicator = if (running) R.drawable.ic_gear_six else 0,
        indicatorColor = FactoryStyle.BLUE,
        blocked = blocked,
        hint = if (running) "Release läuft" else "",
        working = running,
    )

internal class NavigationRowView(context: Context) : AbstractComposeView(context) {
    var item by mutableStateOf(NavigationItem("", R.drawable.ic_minus))
    var open: () -> Unit = {}
    var add: () -> Unit = {}

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun textBlocks() = listOf(item.title, item.hint, item.addLabel.orEmpty())

    @Composable
    override fun Content() {
        YoloTheme { NavigationRowScreen(item, { open() }, { add() }) }
    }
}

internal class NavigationActionView(context: Context) : AbstractComposeView(context) {
    var label by mutableStateOf("")
    var icon by mutableStateOf(R.drawable.ic_minus)
    var blocked by mutableStateOf<String?>(null)
    var loadingReason by mutableStateOf<String?>(null)
    var action: () -> Unit = {}

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        val reason = blocked ?: loadingReason
        YoloTheme {
            ActionHelp(label, reason) {
                IconButton(
                    onClick = { if (blocked == null && loadingReason == null) action() },
                    enabled = reason == null,
                    modifier = Modifier.semantics { stateDescription = reason.orEmpty() },
                ) {
                    Icon(
                        painterResource(icon),
                        label,
                        Modifier.size(20.dp).alpha(if (reason == null) 1f else .5f),
                        tint = Color(FactoryStyle.TEXT),
                    )
                }
            }
        }
    }
}

@Composable
internal fun NavigationRowScreen(item: NavigationItem, open: () -> Unit, add: () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(
                if (item.selected) Color(FactoryStyle.SELECTED) else Color.Transparent,
                RoundedCornerShape(4.dp),
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Allocate row slots outside TooltipBox so its anchor cannot consume the action's width.
        Box(Modifier.weight(1f)) {
            ActionHelp(item.hint.ifEmpty { item.title }, item.blocked) {
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 44.dp)
                        .padding(end = 14.dp)
                        .clickable(enabled = item.blocked == null, onClick = open)
                        .semantics {
                            contentDescription = item.title
                            selected = item.selected
                            stateDescription = item.blocked ?: item.hint
                        },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        Modifier.width(3.dp)
                            .height(24.dp)
                            .background(
                                if (item.selected) Color(FactoryStyle.BLUE) else Color.Transparent
                            )
                    )
                    Icon(
                        painterResource(item.icon),
                        null,
                        Modifier.padding(horizontal = 10.dp)
                            .size(19.dp)
                            .rotate(workRotation(item.working && item.indicator == 0)),
                        tint =
                            Color(
                                if (item.working && item.indicator == 0) FactoryStyle.BLUE
                                else if (item.selected) FactoryStyle.TEXT else FactoryStyle.MUTED
                            ),
                    )
                    Text(
                        item.title,
                        Modifier.weight(1f),
                        color = Color(if (item.selected) FactoryStyle.TEXT else FactoryStyle.MUTED),
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (item.indicator != 0)
                        Icon(
                            painterResource(item.indicator),
                            item.hint,
                            Modifier.padding(start = 6.dp)
                                .size(18.dp)
                                .rotate(workRotation(item.working)),
                            tint = Color(item.indicatorColor),
                        )
                    if (item.count > 0)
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
                                item.count.toString(),
                                color = Color.White,
                                fontSize = 14.sp,
                                lineHeight = 16.sp,
                                maxLines = 1,
                            )
                        }
                }
            }
        }
        item.addLabel?.let { label ->
            Box(Modifier.padding(end = 5.dp).width(88.dp)) {
                ActionHelp(label, item.addBlocked) {
                    Button(
                        onClick = add,
                        enabled = item.addBlocked == null,
                        colors =
                            ButtonDefaults.buttonColors(
                                containerColor = Color(FactoryStyle.PRIMARY),
                                contentColor = Color(FactoryStyle.TEXT),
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

internal data class NavigationAgent(val label: String, val icon: Int, val working: Boolean = false)

internal fun navigationAgentWorking(
    online: Boolean,
    sameProject: Boolean,
    role: String,
    sessions: List<org.json.JSONObject>,
): Boolean =
    online &&
        sameProject &&
        sessions.any {
            it.optString("role") == role &&
                it.optString("state") in listOf("accepted", "finalizing")
        }

internal class AgentNavigationView(context: Context) : AbstractComposeView(context) {
    var agents by mutableStateOf<List<NavigationAgent>>(emptyList())
    var blocked by mutableStateOf<String?>(null)
    var open: (Int) -> Unit = {}

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme {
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
                                stateDescription =
                                    blocked ?: if (agent.working) "Arbeitet" else "Bereit"
                            },
                    ) {
                        Icon(
                            painterResource(agent.icon),
                            agent.label,
                            Modifier.size(18.dp).alpha(workAlpha(agent.working)),
                            tint =
                                Color(if (agent.working) FactoryStyle.BLUE else FactoryStyle.TEXT),
                        )
                    }
                }
            }
        }
    }
}

@Composable
internal fun AgentCardScreen(
    title: String,
    description: String,
    icon: Int,
    status: String,
    color: Int,
    border: Int,
    working: Boolean,
    steerable: String?,
    error: String,
    open: () -> Unit,
) {
    Column(
        Modifier.fillMaxWidth()
            .padding(bottom = 10.dp)
            .workCardSurface(border)
            .clickable(onClick = open)
            .padding(12.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                painterResource(icon),
                null,
                Modifier.padding(end = 8.dp).size(18.dp).alpha(workAlpha(working)),
                tint = Color(if (working) FactoryStyle.BLUE else FactoryStyle.TEXT),
            )
            Text(
                title,
                Modifier.weight(1f),
                color = Color(FactoryStyle.TEXT),
                fontSize = 18.sp,
                fontWeight = androidx.compose.ui.text.font.FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            steerable?.let {
                ActionHelp(it, null) {
                    Icon(
                        painterResource(R.drawable.ic_keyboard),
                        it,
                        Modifier.padding(start = 8.dp).size(18.dp),
                        tint = Color(FactoryStyle.TEXT),
                    )
                }
            }
        }
        ComposeStatusPill(
            status,
            color,
            Modifier.padding(top = 4.dp),
            icon =
                if (color == FactoryStyle.MUTED) 0
                else FactoryStyle.labeledStatusIcon(status, color),
        )
        Text(
            description,
            Modifier.padding(top = 4.dp),
            color = Color(FactoryStyle.MUTED),
            fontSize = 14.sp,
        )
        if (error.isNotEmpty()) Text(error, color = Color(FactoryStyle.RED), fontSize = 14.sp)
    }
}
