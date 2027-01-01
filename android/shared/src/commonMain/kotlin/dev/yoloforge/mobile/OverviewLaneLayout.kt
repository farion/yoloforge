package dev.yoloforge.mobile

object OverviewLaneLayout {
    const val PAGE_PEEK = 12
    const val TOP_MARGIN = 12
    const val HEADING_HEIGHT = 54
    const val HEADING_GAP = 16
    const val SIDE_INSET = 28
    const val BOTTOM_PADDING = 14
}

class OverviewLaneCards(count: Int, expanded: Boolean) {
    private val visibleCount = if (expanded) count else count.coerceAtMost(COLLAPSED_LIMIT)
    val visibleIndices = 0 until visibleCount
    val hiddenCount = count - visibleCount
    val canCollapse = expanded && count > COLLAPSED_LIMIT

    private companion object {
        const val COLLAPSED_LIMIT = 20
    }
}
