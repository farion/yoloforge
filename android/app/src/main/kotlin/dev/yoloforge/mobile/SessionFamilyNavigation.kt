package dev.yoloforge.mobile

import org.json.JSONObject

/** Identity-based roster; archive completion is never a native activity flag. */
internal data class NativeChild(
    val id: String,
    val title: String,
    val status: String,
    val started: Long?,
    val ended: Long?,
) {
    val working
        get() = status == "working"

    val needsInput
        get() = status == "needs_input"
}

internal data class SessionFamilyNavigation(
    val root: String = "",
    val mainSession: String = "",
    val children: List<NativeChild> = emptyList(),
    val shells: List<JSONObject> = emptyList(),
    val count: Int = 0,
    val working: Int = 0,
    val selected: String? = null,
    val next: String? = null,
) {
    val selectedChild
        get() = children.firstOrNull { it.id == selected }

    fun acceptsQuestion(row: JSONObject) = row.optString("session_id") == (selected ?: mainSession)

    fun merge(root: String, page: JSONObject, append: Boolean = false): SessionFamilyNavigation {
        fun clock(row: JSONObject, key: String) =
            if (row.isNull(key)) null else row.optLong(key).takeIf { it > 0 }
        val entries =
            IntentFlow.records(page.optJSONArray("entries")).map {
                NativeChild(
                    it.optString("session_id"),
                    it.optString("title").ifBlank { "Subagent" },
                    it.optString("status", "archived"),
                    clock(it, "started_unix_ms"),
                    clock(it, "ended_unix_ms"),
                )
            }
        val distinct =
            ((if (this.root == root) children else emptyList()) + entries)
                .associateBy { it.id }
                .values
                .filter { it.id != page.optString("main_session_id") }
        return SessionFamilyNavigation(
            root,
            page.optString("main_session_id"),
            distinct.toList(),
            IntentFlow.records(page.optJSONArray("shells"))
                .filter { it.optString("status") == "running" }
                .distinctBy { it.optString("id") },
            page.optInt("count", distinct.size),
            page.optInt("working", distinct.count { it.working }),
            selected.takeIf { this.root == root },
            page.optString("next_after").takeIf { it.isNotBlank() && it != "null" },
        )
    }
}
