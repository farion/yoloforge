package dev.yoloforge.mobile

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
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class ConnectionItem(
    val key: String,
    val name: String,
    val detail: String,
    val icon: Int,
    val color: Int,
    val sync: SyncStatus?,
    val info: InfoTooltip,
) {
    fun hint() = info.plainText()
}

@Composable
fun ConnectionStrip(
    items: List<ConnectionItem>,
    painter: @Composable (Int) -> Painter,
    open: (String) -> Unit,
) {
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val columnWidth = if (items.size < 4) minOf(64.dp, maxWidth / 4) else maxWidth / 4
        Row(
            Modifier.horizontalScroll(rememberScrollState()).semantics {
                contentDescription = "Verbindungsübersicht"
            }
        ) {
            for (item in items) ConnectionHeaderCard(
                item,
                painter(item.icon),
                Modifier.width(columnWidth),
            ) {
                open(item.key)
            }
        }
    }
}

@Composable
private fun ConnectionHeaderCard(
    item: ConnectionItem,
    icon: Painter,
    modifier: Modifier,
    open: () -> Unit,
) {
    val hint = item.hint()
    ActionHelp(hint, null) {
        Column(
            modifier
                .heightIn(min = 48.dp)
                .semantics {
                    contentDescription = hint
                    stateDescription = item.sync?.label ?: ""
                }
                .clickable(role = Role.Button, onClick = open)
                .padding(horizontal = 3.dp, vertical = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(icon, null, Modifier.size(16.dp), tint = Color(item.color))
            Box(
                Modifier.padding(vertical = 2.dp)
                    .size(16.dp, 4.dp)
                    .background(item.sync?.let { Color(it.color()) } ?: Color.Transparent)
            )
            Text(
                item.name,
                color = Color(FactoryColors.TEXT),
                fontSize = 10.sp,
                lineHeight = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                item.detail,
                color = Color(FactoryColors.MUTED),
                fontSize = 9.sp,
                lineHeight = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
