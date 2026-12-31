package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout

/** Keep filters (including in-progress search input) mounted while a page is read. */
internal class IntentListShell(
    private val context: Context,
    private val select: (Int) -> Unit,
    private val search: (String) -> Unit,
) {
    internal val view = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    internal val filters = CollectionContent(context)
    internal val rows = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

    init {
        view.addView(filters, LinearLayout.LayoutParams(-1, -2))
        view.addView(rows, LinearLayout.LayoutParams(-1, -2))
    }

    fun filters(bucket: Int, query: String, counts: List<Int>) {
        val titles = listOf("Queue", "Entwurf", "Archiv")
        filters.show(titles + "Intents durchsuchen …") {
            CollectionFilters(
                titles.mapIndexed { index, title -> CollectionTab(title, counts[index]) },
                bucket,
                select,
                query,
                search,
            )
        }
    }

    fun loading() {
        rows.removeAllViews()
        rows.addView(
            ContentSkeleton(context, ContentSkeleton.Kind.INTENTS),
            LinearLayout.LayoutParams(-1, FactoryStyle.dp(context, 448)),
        )
    }
}
