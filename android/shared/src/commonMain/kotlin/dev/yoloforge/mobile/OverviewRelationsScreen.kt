package dev.yoloforge.mobile

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

data class OverviewRelationsLabels(
    val hint: String,
    val prerequisite: String,
    val dependent: String,
    val outside: String,
    val up: String,
    val down: String,
    val close: String,
)

@Composable
fun OverviewRelationsControls(
    intents: List<OverviewRelationIntent>,
    selected: String?,
    waiting: List<String>,
    visible: Set<String>,
    enabled: Boolean,
    labels: OverviewRelationsLabels,
    move: (String, String?) -> Unit,
    close: () -> Unit,
) {
    val source = intents.find { it.id == selected }
    Column {
        Text(labels.hint)
        if (source != null) {
            Text(source.title)
            Row {
                val index = waiting.indexOf(source.id)
                TextButton(
                    onClick = {
                        move(source.id, OverviewRelations.moveBefore(waiting, source.id, false))
                    },
                    enabled = enabled && index > 0,
                ) {
                    Text(labels.up)
                }
                TextButton(
                    onClick = {
                        move(source.id, OverviewRelations.moveBefore(waiting, source.id, true))
                    },
                    enabled = enabled && index >= 0 && index + 1 < waiting.size,
                ) {
                    Text(labels.down)
                }
                TextButton(onClick = close) { Text(labels.close) }
            }
            OverviewRelations.direct(intents, selected).forEach {
                val prefix = if (it.prerequisite) labels.prerequisite else labels.dependent
                val outside = if (it.intent.id !in visible) " · ${labels.outside}" else ""
                Text("$prefix: ${it.intent.title}$outside")
            }
        }
    }
}

@Composable
fun OverviewRelationsCanvas(
    intents: List<OverviewRelationIntent>,
    selected: String?,
    bounds: Map<String, Rect>,
) {
    Canvas(Modifier.fillMaxSize()) {
        val source = bounds[selected] ?: return@Canvas
        val viewport = Rect(Offset.Zero, size)
        drawRoundRect(
            Color.White,
            source.topLeft - Offset(3.dp.toPx(), 3.dp.toPx()),
            Size(source.width + 6.dp.toPx(), source.height + 6.dp.toPx()),
            style = Stroke(2.dp.toPx()),
        )
        OverviewRelations.direct(intents, selected).forEach { relation ->
            val target = bounds[relation.intent.id]
            val color = if (relation.prerequisite) Color(0xff63d2dd) else Color(0xffe3b76f)
            val endpoint =
                if (OverviewRelations.visible(target, viewport)) target!!.centerRight
                else
                    Offset(
                        source.right,
                        if ((target?.center?.y ?: -1f) < 0f) 4.dp.toPx()
                        else size.height - 4.dp.toPx(),
                    )
            if (target != null && target.overlaps(viewport)) {
                drawRoundRect(
                    color.copy(alpha = 0.4f),
                    target.topLeft,
                    target.size,
                    style = Stroke(2.dp.toPx()),
                )
            }
            // Same-lane and off-page edges stay in the lane's outside gutter.
            val gutter = source.right + 10.dp.toPx()
            val endGutter = endpoint.x + 10.dp.toPx()
            val corridor =
                (OverviewLaneLayout.TOP_MARGIN +
                        OverviewLaneLayout.HEADING_HEIGHT +
                        OverviewLaneLayout.HEADING_GAP / 2)
                    .dp
                    .toPx()
            var points =
                listOf(
                    source.centerRight,
                    Offset(gutter, source.center.y),
                    Offset(gutter, corridor),
                    Offset(endGutter, corridor),
                    Offset(endGutter, endpoint.y),
                    endpoint,
                )
            if (relation.prerequisite) points = points.reversed()
            val effect =
                if (relation.prerequisite)
                    PathEffect.dashPathEffect(floatArrayOf(8.dp.toPx(), 5.dp.toPx()))
                else null
            points.zipWithNext().forEach { (from, to) ->
                drawLine(color, from, to, 1.5.dp.toPx(), pathEffect = effect)
            }
            val tip = points.last()
            val delta = tip - points[points.lastIndex - 1]
            val length = delta.getDistance()
            if (length > 0f) {
                val direction = delta / length
                val normal = Offset(-direction.y, direction.x)
                drawLine(
                    color,
                    tip,
                    tip - direction * 8.dp.toPx() + normal * 4.dp.toPx(),
                    2.dp.toPx(),
                )
                drawLine(
                    color,
                    tip,
                    tip - direction * 8.dp.toPx() - normal * 4.dp.toPx(),
                    2.dp.toPx(),
                )
            }
        }
    }
}
