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
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class AutomationPreview(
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
fun AutomationBlockScreen(
    key: String,
    title: String,
    content: AutomationPreview,
    statusColor: Int,
    expandedKeys: MutableSet<String>,
    fullLabel: String,
    full: (() -> Unit)?,
    deterministic: Boolean = false,
    disclosurePainter: @Composable (Boolean) -> Painter,
    factoryPainter: @Composable () -> Painter,
    statusPill: @Composable (String, Int) -> Unit = { label, color ->
        StatusPillScreen(label, color)
    },
) {
    val expansion =
        remember(key, expandedKeys) { TranscriptDisclosureExpansion(expandedKeys, listOf(key)) }
    var open by remember(expansion) { mutableStateOf(expansion.open) }
    val activityColor = if (deterministic) FactoryColors.MUTED else FactoryColors.PETROL
    val marker =
        if (deterministic || key.startsWith("git/")) Modifier.background(Color(FactoryColors.PANEL))
        else Modifier.factoryOrigin()
    Column(marker.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)) {
        Row(
            Modifier.fillMaxWidth()
                .clickable { open = expansion.toggle() }
                .semantics {
                    contentDescription = title
                    stateDescription = if (open) "Ausgeklappt" else "Eingeklappt"
                }
        ) {
            Icon(disclosurePainter(open), null, tint = Color(activityColor))
            if (deterministic) DeterministicStepIcon(factoryPainter(), activityColor)
            Text(
                content.heading,
                Modifier.weight(1f).padding(start = 6.dp),
                color = Color(activityColor),
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
            )
            content.status?.let { statusPill(it, statusColor) }
        }
        if (open)
            Column(Modifier.padding(start = 22.dp)) {
                SelectionContainer {
                    Text(
                        content.preview,
                        color = Color(FactoryColors.TEXT),
                        fontFamily = FontFamily.Monospace,
                    )
                }
                full?.let { CollectionAction(fullLabel, it) }
            }
    }
}

private fun Modifier.factoryOrigin(handoff: Boolean = false): Modifier =
    background(Color(0xff142a2e)).drawBehind {
        val width = 5.dp.toPx()
        drawRect(
            Color(FactoryColors.PETROL),
            topLeft = Offset(if (handoff) size.width - width else 0f, 0f),
            size = Size(width, size.height),
        )
    }

@Composable
fun FactoryTimelineScreen(
    text: String,
    handoff: Boolean,
    actionLabel: String? = null,
    action: (() -> Unit)? = null,
    deterministic: Boolean = false,
    factoryPainter: @Composable () -> Painter,
) {
    Column(
        Modifier.fillMaxWidth().factoryOrigin(handoff).padding(horizontal = 12.dp, vertical = 4.dp)
    ) {
        Row {
            if (deterministic) DeterministicStepIcon(factoryPainter())
            SelectionContainer {
                Text(
                    text,
                    color = Color(FactoryColors.PETROL),
                    fontSize = 14.sp,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
        if (actionLabel != null && action != null) CollectionAction(actionLabel, action)
    }
}

@Composable
fun FactoryTimelineActionScreen(
    title: String,
    deterministic: Boolean = false,
    statusColor: Int = FactoryColors.BLUE,
    action: () -> Unit,
    factoryPainter: @Composable () -> Painter,
    statusPill: @Composable (String, Int) -> Unit = { label, color ->
        StatusPillScreen(label, color)
    },
    conversationAction: @Composable () -> Unit,
) {
    if (deterministic) {
        val content = AutomationPreview.from(title, "", true)
        Row(
            Modifier.fillMaxWidth()
                .background(Color(FactoryColors.PANEL))
                .clickable(onClick = action)
                .heightIn(min = 48.dp)
                .padding(horizontal = 12.dp, vertical = 6.dp)
                .semantics { contentDescription = title },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DeterministicStepIcon(factoryPainter())
            Text(
                content.heading,
                Modifier.weight(1f).padding(horizontal = 6.dp),
                color = Color(FactoryColors.PETROL),
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
            )
            content.status?.let { statusPill(it, statusColor) }
        }
        return
    }
    Column(Modifier.fillMaxWidth().factoryOrigin().padding(horizontal = 12.dp, vertical = 4.dp)) {
        conversationAction()
    }
}

@Composable
private fun DeterministicStepIcon(painter: Painter, color: Int = FactoryColors.PETROL) {
    Icon(painter, "Deterministischer Schritt", Modifier.size(18.dp), tint = Color(color))
}
