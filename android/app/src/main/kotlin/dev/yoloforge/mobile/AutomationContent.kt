package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class AutomationPreview(
    val heading: String,
    val status: String?,
    val preview: String,
    val cut: Boolean,
) {
    companion object {
        fun from(title: String, details: String, statusBadge: Boolean): AutomationPreview {
            val separator = if (statusBadge) title.lastIndexOf(" · ") else -1
            val preview = ToolPreview(true)
            val text = preview.take(details)
            return AutomationPreview(
                if (separator > 0) title.substring(0, separator) else title,
                if (separator > 0) title.substring(separator + 3) else null,
                text,
                preview.cut,
            )
        }
    }
}

@Composable
internal fun AutomationBlockScreen(
    key: String,
    title: String,
    content: AutomationPreview,
    statusColor: Int,
    expandedKeys: MutableSet<String>,
    fullLabel: String,
    full: (() -> Unit)?,
    deterministic: Boolean = false,
) {
    var open by remember(key, expandedKeys) { mutableStateOf(key in expandedKeys) }
    val activityColor = if (deterministic) FactoryStyle.MUTED else FactoryStyle.PETROL
    val marker =
        if (deterministic || key.startsWith("git/")) Modifier.background(Color(FactoryStyle.PANEL))
        else Modifier.factoryOrigin()
    Column(marker.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)) {
        Row(
            Modifier.fillMaxWidth()
                .clickable {
                    open = !open
                    if (open) expandedKeys.add(key) else expandedKeys.remove(key)
                }
                .semantics {
                    contentDescription = title
                    stateDescription = if (open) "Ausgeklappt" else "Eingeklappt"
                }
        ) {
            Icon(
                painterResource(if (open) R.drawable.ic_minus else R.drawable.ic_plus),
                null,
                tint = Color(activityColor),
            )
            if (deterministic)
                Icon(
                    painterResource(R.drawable.ic_factory),
                    "Deterministischer Schritt",
                    Modifier.size(18.dp),
                    tint = Color(activityColor),
                )
            Text(
                content.heading,
                Modifier.weight(1f).padding(start = 6.dp),
                color = Color(activityColor),
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
            )
            content.status?.let { ComposeStatusPill(it, statusColor) }
        }
        if (open)
            Column(Modifier.padding(start = 22.dp)) {
                SelectionContainer {
                    Text(
                        content.preview,
                        color = Color(FactoryStyle.TEXT),
                        fontFamily = FontFamily.Monospace,
                    )
                }
                full?.let { CollectionAction(fullLabel, it) }
            }
    }
}

internal fun Modifier.factoryOrigin(handoff: Boolean = false): Modifier =
    background(Color(FactoryStyle.FACTORY_BACKGROUND)).drawBehind {
        val width = 5.dp.toPx()
        drawRect(
            Color(FactoryStyle.PETROL),
            topLeft = Offset(if (handoff) size.width - width else 0f, 0f),
            size = Size(width, size.height),
        )
    }

@Composable
internal fun FactoryTimelineScreen(
    text: String,
    handoff: Boolean,
    actionLabel: String? = null,
    action: (() -> Unit)? = null,
    deterministic: Boolean = false,
) {
    Column(
        Modifier.fillMaxWidth().factoryOrigin(handoff).padding(horizontal = 12.dp, vertical = 4.dp)
    ) {
        Row {
            if (deterministic)
                Icon(
                    painterResource(R.drawable.ic_factory),
                    "Deterministischer Schritt",
                    Modifier.size(18.dp),
                    tint = Color(FactoryStyle.PETROL),
                )
            SelectionContainer {
                Text(
                    text,
                    color = Color(FactoryStyle.PETROL),
                    fontSize = 14.sp,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
        if (actionLabel != null && action != null) CollectionAction(actionLabel, action)
    }
}

@Composable
internal fun FactoryTimelineActionScreen(
    title: String,
    running: Boolean,
    deterministic: Boolean = false,
    statusColor: Int = FactoryStyle.BLUE,
    action: () -> Unit,
) {
    if (deterministic) {
        val content = AutomationPreview.from(title, "", true)
        Row(
            Modifier.fillMaxWidth()
                .background(Color(FactoryStyle.PANEL))
                .clickable(onClick = action)
                .heightIn(min = 48.dp)
                .padding(horizontal = 12.dp, vertical = 6.dp)
                .semantics { contentDescription = title },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                painterResource(R.drawable.ic_factory),
                "Deterministischer Schritt",
                Modifier.size(18.dp),
                tint = Color(FactoryStyle.PETROL),
            )
            Text(
                content.heading,
                Modifier.weight(1f).padding(horizontal = 6.dp),
                color = Color(FactoryStyle.PETROL),
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
            )
            content.status?.let { ComposeStatusPill(it, statusColor) }
        }
        return
    }
    Column(Modifier.fillMaxWidth().factoryOrigin().padding(horizontal = 12.dp, vertical = 4.dp)) {
        ConversationActionScreen(title, null, false, running, action)
    }
}
