package dev.yoloforge.mobile

import android.content.Context
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.painterResource

/** Pager/vertical-scroll boundary only. Heading, connector and expansion content are Compose. */
internal class OverviewLane(
    context: Context,
    private val title: String?,
    icon: Int,
    before: Boolean,
    after: Boolean,
) : FrameLayout(context) {
    val scroll = ScrollView(context)
    val cards = LinearLayout(context)
    private var caption by mutableStateOf("")
    private val heading = CollectionContent(context)

    constructor(context: Context) : this(context, "", R.drawable.ic_pulse, false, false)

    init {
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        addView(
            column,
            LayoutParams(-1, -1).apply {
                topMargin = FactoryStyle.dp(context, OverviewLaneLayout.TOP_MARGIN)
            },
        )
        heading.apply {
            show(listOf(title.orEmpty())) {
                OverviewLaneHeading(caption, painterResource(icon), before, after)
            }
        }
        column.addView(
            heading,
            LinearLayout.LayoutParams(
                    -1,
                    FactoryStyle.dp(context, OverviewLaneLayout.HEADING_HEIGHT),
                )
                .apply { bottomMargin = FactoryStyle.dp(context, OverviewLaneLayout.HEADING_GAP) },
        )
        scroll.isFillViewport = true
        column.addView(
            scroll,
            LinearLayout.LayoutParams(-1, 0, 1f).apply {
                marginStart = FactoryStyle.dp(context, OverviewLaneLayout.SIDE_INSET)
                marginEnd = marginStart
            },
        )
        cards.orientation = LinearLayout.VERTICAL
        cards.setPadding(0, 0, 0, FactoryStyle.dp(context, OverviewLaneLayout.BOTTOM_PADDING))
        scroll.addView(cards)
    }

    fun setCount(count: Int, limit: Int) {
        caption =
            if (limit > 0)
                resources.getQuantityString(
                    R.plurals.overview_lane_count_limit,
                    count,
                    title,
                    count,
                    limit,
                )
            else context.getString(R.string.overview_lane_count, title, count)
        heading.labels(listOf(caption))
    }

    fun setCapacity(occupied: Int, limit: Int, waiting: Int) {
        caption =
            resources.getQuantityString(
                R.plurals.overview_lane_capacity,
                waiting,
                title,
                occupied,
                limit,
                waiting,
            )
        heading.labels(listOf(caption))
    }

    fun setCards(count: Int, expanded: Boolean, addCard: (Int) -> Unit, toggle: () -> Unit) {
        cards.removeAllViews()
        val presentation = OverviewLaneCards(count, expanded)
        for (index in presentation.visibleIndices) addCard(index)
        val label =
            when {
                presentation.canCollapse -> context.getString(R.string.overview_show_less)
                presentation.hiddenCount > 0 ->
                    resources.getQuantityString(
                        R.plurals.overview_more_intents,
                        presentation.hiddenCount,
                        presentation.hiddenCount,
                    )
                else -> return
            }
        cards.addView(
            CollectionContent(context).apply {
                show(listOf(label)) { CollectionAction(label, toggle) }
            },
            LinearLayout.LayoutParams(-1, -2),
        )
    }
}
