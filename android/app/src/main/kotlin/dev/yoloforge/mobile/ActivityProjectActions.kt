package dev.yoloforge.mobile

import androidx.core.view.isEmpty

import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import java.util.Arrays
import org.json.JSONObject

internal fun MainActivity.project() {
    if (showEmptyProjectPage()) return
    section = Section.INTENTS
    if (!scopedView(
            "tasks",
            intentQuery,
            "",
            false,
            arrayOf<String>("active", "draft", "archive")[intentBucket],
            Runnable { this.project() })
    ) return
    section = Section.INTENTS
    sectionScreen("Intents")
    val p = find("projects", projectId)
    if (p == null) {
        collectionContent(labels = listOf("Wähle im Menü ein Projekt aus.")) { CollectionMessage("Wähle im Menü ein Projekt aus.") }
        return
    }
    val list = LinearLayout(this)
    list.setOrientation(LinearLayout.VERTICAL)
    val titles = arrayOf<String>("Queue", "Entwurf", "Archiv")
    collectionContent(labels = titles.toList() + "Intents durchsuchen …") {
        CollectionFilters(titles.mapIndexed { index, title ->
            CollectionTab(title, intentCount(arrayOf("active", "draft", "archive")[index]))
        }, intentBucket, { index -> intentBucket = index; project() }, intentQuery,
            { query -> intentQuery = query; project() })
    }
    page.addView(list)
    val flow = IntentFlow(snapshot)
    val buckets: MutableList<MutableList<JSONObject>?> =
        Arrays.asList<MutableList<JSONObject>?>(
            ArrayList<JSONObject>(),
            ArrayList<JSONObject>(),
            ArrayList<JSONObject>()
        )
    for (ticket in records(array("tickets"))) {
        if (projectId == ticket.optString("project_id")) buckets.get(flow.bucket(ticket))!!
            .add(ticket)
    }
    val render = Runnable {
        list.removeAllViews()
        val query = intentQuery.trim { it <= ' ' }.lowercase()
        for (ticket in buckets.get(intentBucket)!!) {
            intentCard(list, flow, ticket, false)
        }
        if (list.isEmpty()) emptyList(
            list,
            if (query.isEmpty()) "Keine Intents in dieser Ansicht." else "Keine passenden Intents."
        )
    }
    render.run()
    pageNavigation(Runnable { this.project() })
}

internal fun MainActivity.intentCount(bucket: String?): Int {
    val counts = if (snapshot == null) null else snapshot!!.optJSONArray("_counts")
    if (counts != null) for (i in 0..<counts.length()) {
        val count = counts.optJSONObject(i)
        if (count != null && projectId == count.optString("project_id")) return count.optInt(
            bucket,
            -1
        )
    }
    return -1
}
