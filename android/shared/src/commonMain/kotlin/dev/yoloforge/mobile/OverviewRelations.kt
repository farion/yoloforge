package dev.yoloforge.mobile

import androidx.compose.ui.geometry.Rect

data class OverviewRelationIntent(
    val id: String,
    val title: String,
    val prerequisites: List<String>,
    val movable: Boolean,
    val priority: Int,
    val created: Long,
)

data class OverviewRelation(val intent: OverviewRelationIntent, val prerequisite: Boolean)

object OverviewRelations {
    fun direct(intents: List<OverviewRelationIntent>, selected: String?): List<OverviewRelation> {
        val source = intents.find { it.id == selected } ?: return emptyList()
        return intents.mapNotNull {
            when {
                it.id in source.prerequisites -> OverviewRelation(it, true)
                selected in it.prerequisites -> OverviewRelation(it, false)
                else -> null
            }
        }
    }

    fun waiting(intents: List<OverviewRelationIntent>, order: List<String>): List<String> {
        val positions = order.withIndex().associate { it.value to it.index }
        return intents
            .filter { it.movable }
            .sortedWith(
                compareBy<OverviewRelationIntent> { positions[it.id] ?: Int.MAX_VALUE }
                    .thenByDescending { it.priority }
                    .thenBy { it.created }
                    .thenBy { it.id }
            )
            .map { it.id }
    }

    fun moveBefore(waiting: List<String>, selected: String, down: Boolean): String? {
        val index = waiting.indexOf(selected)
        return if (down) waiting.getOrNull(index + 2) else waiting.getOrNull(index - 1)
    }

    fun visible(rect: Rect?, viewport: Rect): Boolean = rect != null && rect.overlaps(viewport)
}
