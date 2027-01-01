package dev.yoloforge.mobile

import androidx.core.view.isEmpty
import java.util.Arrays
import org.json.JSONObject

internal fun MainActivity.project() {
    if (showEmptyProjectPage()) return
    section = Section.INTENTS
    if (intentListShell == null) {
        val header = sectionScreen("Intents", true, find("projects", projectId))
        cardPreviewToggle(header, intentPreview) {
            intentPreview = it
            project()
        }
        intentListShell =
            IntentListShell(
                    this,
                    { index ->
                        if (intentBucket != index) {
                            intentBucket = index
                            project()
                        }
                    },
                    { query ->
                        intentQuery = query
                        project()
                    },
                )
                .also { page.addView(it.view) }
    }
    val shell = requireNotNull(intentListShell)
    shell.filters(
        intentBucket,
        intentQuery,
        listOf("active", "draft", "archive").map { intentCount(it) },
    )
    if (
        !scopedView(
            "tasks",
            intentQuery,
            "",
            false,
            arrayOf<String>("active", "draft", "archive")[intentBucket],
            { this.project() },
            retainedRows = shell.rows,
        )
    ) {
        shell.loading()
        return
    }
    shell.rows.removeAllViews()
    val p = find("projects", projectId)
    if (p == null) {
        collectionContent(shell.rows, listOf("Wähle im Menü ein Projekt aus.")) {
            CollectionMessage("Wähle im Menü ein Projekt aus.")
        }
        return
    }
    val list = shell.rows
    val flow = intentFlow()
    val buckets: MutableList<MutableList<JSONObject>?> =
        Arrays.asList<MutableList<JSONObject>?>(
            ArrayList<JSONObject>(),
            ArrayList<JSONObject>(),
            ArrayList<JSONObject>(),
        )
    for (ticket in flow.list("tickets")) {
        if (projectId == ticket.optString("project_id"))
            buckets.get(flow.bucket(ticket))!!.add(ticket)
    }
    val render: () -> Unit = {
        list.removeAllViews()
        val query = TextPolicy.trim(intentQuery).lowercase()
        for (ticket in buckets.get(intentBucket)!!) {
            intentCard(list, flow, ticket, intentPreview)
        }
        if (list.isEmpty())
            emptyList(
                list,
                if (query.isEmpty()) "Keine Intents in dieser Ansicht."
                else "Keine passenden Intents.",
            )
    }
    render()
    pageNavigation({ this.project() }, list)
}

internal fun MainActivity.intentCount(bucket: String?): Int {
    val counts = loadedView?.response?.optJSONArray("counts")
    if (counts != null)
        for (i in 0..<counts.length()) {
            val count = counts.optJSONObject(i)
            if (count != null && projectId == count.optString("project_id"))
                return count.optInt(bucket, -1)
        }
    return -1
}
