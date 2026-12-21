package dev.yoloforge.mobile

import org.json.JSONObject

/** UI-thread state scoped to a project and a running Factory, not to a screen. */
internal class ProjectSyncCache {
    data class Scope(private val project: String, private val bootId: String) {
        fun project(): String = project
        fun bootId(): String = bootId
    }

    data class Read(private val scope: Scope) {
        fun scope(): Scope = scope
    }

    private var scope: Scope? = null
    private var pending: Read? = null
    private var status: JSONObject? = null
    private var failed = false
    private var targetCursor = ""

    fun select(project: String?, bootId: String) {
        val next = if (project.isNullOrEmpty() || bootId.isEmpty()) null else Scope(project, bootId)
        if (scope == next) return
        scope = next
        pending = null
        status = null
        failed = false
        targetCursor = ""
    }

    fun status(project: String?): JSONObject? = if (scope != null && scope?.project() == project) status else null
    fun failed(project: String?): Boolean = scope != null && scope?.project() == project && failed

    fun begin(): Read? {
        val selected = scope ?: return null
        if (pending != null) return null
        return Read(selected).also { pending = it }
    }

    fun targetCursor(): String = targetCursor

    fun showTargetsAfter(cursor: String) {
        targetCursor = cursor
        pending = null
        status?.remove("copies")
        status?.remove("copies_read_failed")
    }

    fun complete(read: Read?, response: JSONObject?): Boolean {
        if (read == null || read !== pending) return false
        pending = null
        if (response == null || scope?.bootId() != IntentFlow.field(response, "boot_id")) {
            val changed = !failed && status == null
            failed = true
            return changed
        }
        failed = false
        if (status != null && status.toString() == response.toString()) return false
        status = response
        return true
    }
}
