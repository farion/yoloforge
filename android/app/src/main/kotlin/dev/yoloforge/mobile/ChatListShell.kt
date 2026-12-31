package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import org.json.JSONObject

/** Navigation/filter chrome survives page reads; only rows are replaced. */
internal class ChatListShell(private val context: Context, private val select: (Boolean) -> Unit) {
    internal val view = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    internal val filters = CollectionContent(context)
    internal val rows = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

    init {
        view.addView(filters, LinearLayout.LayoutParams(-1, -2))
        view.addView(rows, LinearLayout.LayoutParams(-1, -2))
    }

    fun filters(archived: Boolean, counts: JSONObject?) {
        filters.show(listOf("Offen", "Archiviert")) {
            CollectionFilters(
                listOf("Offen", "Archiviert").mapIndexed { index, title ->
                    CollectionTab(
                        title,
                        counts?.optInt(if (index == 1) "archive" else "active", -1) ?: -1,
                    )
                },
                if (archived) 1 else 0,
                { select(it == 1) },
            )
        }
    }

    fun loading() {
        rows.removeAllViews()
        rows.addView(
            ContentSkeleton(context, ContentSkeleton.Kind.CHATS),
            LinearLayout.LayoutParams(-1, FactoryStyle.dp(context, 448)),
        )
    }
}
