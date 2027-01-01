package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource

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
    var checked by mutableStateOf<Boolean?>(null)
    var label by mutableStateOf("")
    var icon by mutableIntStateOf(R.drawable.ic_minus)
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
            NavigationActionScreen(label, painterResource(icon), reason, checked) {
                if (blocked == null && loadingReason == null) action()
            }
        }
    }
}

@Composable
internal fun NavigationRowScreen(item: NavigationItem, open: () -> Unit, add: () -> Unit = {}) {
    NavigationRowScreen(
        title = item.title,
        icon = painterResource(item.icon),
        isSelected = item.selected,
        blocked = item.blocked,
        count = item.count,
        indicator = if (item.indicator == 0) null else painterResource(item.indicator),
        indicatorColor = item.indicatorColor,
        hint = item.hint,
        working = item.working,
        addLabel = item.addLabel,
        addBlocked = item.addBlocked,
        rotation = { workRotation(it) },
        open = open,
        add = add,
    )
}

internal typealias NavigationAgent = NavigationAgentItem<Int>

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
            AgentNavigationScreen(agents, blocked, { painterResource(it) }, { workAlpha(it) }) {
                open(it)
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
    AgentCardScreen(
        title,
        description,
        painterResource(icon),
        working,
        workAlpha(working),
        steerable,
        keyboard = { painterResource(R.drawable.ic_keyboard) },
        error = error,
        open = open,
        surface = Modifier.workCardSurface(border),
        status = { modifier ->
            ComposeStatusPill(
                status,
                color,
                modifier,
                icon =
                    if (color == FactoryStyle.MUTED) 0
                    else FactoryStyle.labeledStatusIcon(status, color),
            )
        },
    )
}
