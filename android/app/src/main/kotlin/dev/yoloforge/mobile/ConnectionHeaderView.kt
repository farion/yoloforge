package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The host only attaches to the Activity; columns, scrolling, tooltips and actions are Compose. */
internal class ConnectionHeaderView(context: Context) : AbstractComposeView(context) {
    private var displayed by mutableStateOf<List<ConnectionHeader.Item>>(emptyList())
    private var openAction: ((String) -> Unit)? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun render(items: List<ConnectionHeader.Item>, open: (String) -> Unit) {
        openAction = open
        if (displayed != items) displayed = items.toList()
    }

    // Native integration tests use host coordinates, never Compose's private implementation Views.
    fun textBlocks(): List<String> = displayed.flatMap { listOf(it.name, it.detail) }

    @Composable
    override fun Content() {
        YoloTheme { ConnectionHeaderScreen(displayed) { openAction?.invoke(it) } }
    }
}

@Composable
internal fun ConnectionHeaderScreen(items: List<ConnectionHeader.Item>, open: (String) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val columnWidth = (maxWidth / 4).coerceAtMost(64.dp)
        Row(
            Modifier.horizontalScroll(rememberScrollState()).semantics {
                contentDescription = "Verbindungsübersicht"
            }
        ) {
            for (item in items) ConnectionHeaderCard(item, Modifier.width(columnWidth)) {
                open(item.key)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ConnectionHeaderCard(
    item: ConnectionHeader.Item,
    modifier: Modifier,
    open: () -> Unit,
) {
    TooltipBox(
        positionProvider =
            TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(item.hint()) } },
        state = rememberTooltipState(),
    ) {
        Column(
            modifier
                .heightIn(min = 48.dp)
                .semantics {
                    contentDescription = item.hint()
                    stateDescription = item.sync?.label ?: ""
                }
                .clickable(role = Role.Button, onClick = open)
                .padding(horizontal = 3.dp, vertical = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(painterResource(item.icon), null, Modifier.size(16.dp), tint = Color(item.color))
            Box(
                Modifier.padding(vertical = 2.dp)
                    .size(16.dp, 4.dp)
                    .background(item.sync?.let { Color(it.color()) } ?: Color.Transparent)
            )
            Text(
                item.name,
                color = Color(FactoryStyle.TEXT),
                fontSize = 10.sp,
                lineHeight = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                item.detail,
                color = Color(FactoryStyle.MUTED),
                fontSize = 9.sp,
                lineHeight = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
