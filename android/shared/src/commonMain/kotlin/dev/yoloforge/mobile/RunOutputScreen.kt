package dev.yoloforge.mobile

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class ReleaseLogUi(
    val title: String,
    val status: String?,
    val color: Int,
    val details: List<String>,
    val script: String?,
    val running: Boolean,
    val cancel: Boolean,
    val connectionLost: Boolean,
    val offline: Boolean,
    val failed: Boolean,
    val loading: Boolean,
    val log: String?,
)

@Composable
fun ReleaseOutputScreen(
    state: ReleaseLogUi,
    platform: TranscriptPlatform,
    statusIcon: Painter?,
    cancel: () -> Unit,
) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        state.status?.let {
            Row(
                Modifier.background(
                        Color(FactoryColors.pillFill(state.color)),
                        RoundedCornerShape(6.dp),
                    )
                    .padding(horizontal = 9.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (statusIcon != null)
                    Icon(statusIcon, null, Modifier.size(12.dp), tint = Color.White)
                Text(it, color = Color.White, fontSize = 12.sp)
            }
        }
        state.details.take(2).forEach { ReleaseDetail(it) }
        state.script?.let {
            Row {
                if (state.running) TranscriptActivityMark(platform)
                ReleaseDetail(it)
            }
        }
        state.details.drop(2).forEach { ReleaseDetail(it) }
        if (state.cancel) TextButton(onClick = cancel) { Text("Release abbrechen") }
        if (state.connectionLost)
            ReleaseDetail("Runner nicht erreichbar. Das Skript kann noch laufen.")
        Text("Release-Log", color = Color(FactoryColors.MUTED), fontSize = 13.sp)
        if (state.offline) ReleaseDetail("Keine Verbindung zur Factory.")
        else if (state.failed) ReleaseDetail("Release-Log konnte nicht geladen werden.")
        else if (state.loading) ReleaseLogSkeleton()
        state.log?.let { SelectableRunLog(it) }
    }
}

@Composable
fun ValidationOutputScreen(
    status: String,
    text: String,
    running: Boolean,
    platform: TranscriptPlatform,
) {
    Column {
        Text(status, color = Color(FactoryColors.TEXT), fontSize = 14.sp)
        SelectableRunLog(text, Modifier.padding(10.dp)) {
            if (running) TranscriptActivityMark(platform)
        }
    }
}

@Composable
private fun SelectableRunLog(
    text: String,
    modifier: Modifier = Modifier,
    leading: @Composable () -> Unit = {},
) {
    SelectionContainer {
        Row(modifier) {
            leading()
            TranscriptText(AnnotatedString(text), FactoryColors.TEXT)
        }
    }
}

@Composable
private fun ReleaseDetail(text: String) {
    SelectionContainer { Text(text, color = Color(FactoryColors.TEXT), fontSize = 15.sp) }
}

@Composable
private fun ReleaseLogSkeleton() {
    Canvas(Modifier.fillMaxWidth().height(144.dp)) {
        repeat(5) { line ->
            drawRect(
                Color(FactoryColors.CELL),
                Offset(0f, line * 26.dp.toPx()),
                Size(size.width * if (line % 2 == 0) .85f else .65f, 14.dp.toPx()),
            )
        }
    }
}
