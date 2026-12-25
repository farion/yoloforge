package dev.yoloforge.mobile

import org.json.JSONObject

/** UI-thread state scoped to a project and a running Factory, not to a screen. */
internal class ProjectSyncCache {
    data class Scope(private val project: String, private val bootId: String) {
        fun project(): String = project
        fun bootId(): String = bootId
    }

    data class Read(private val scope: Scope, val eventCursor: Long = 0,
                    val compare: Boolean = false, val allCopies: Boolean = false) {
        fun scope(): Scope = scope
    }

    private var scope: Scope? = null
    private var pending: Read? = null
    private var status: JSONObject? = null
    private var failed = false
    private var targetCursor = ""
    private var observed: Read? = null

    fun select(project: String?, bootId: String) {
        val next = if (project.isNullOrEmpty() || bootId.isEmpty()) null else Scope(project, bootId)
        if (scope == next) return
        scope = next
        pending = null
        status = null
        failed = false
        targetCursor = ""
        observed = null
    }

    fun status(project: String?): JSONObject? = if (scope != null && scope?.project() == project) status else null
    fun failed(project: String?): Boolean = scope != null && scope?.project() == project && failed

    fun begin(eventCursor: Long = 0, compare: Boolean = false, allCopies: Boolean = false): Read? {
        val selected = scope ?: return null
        if (pending != null) return null
        val next = Read(selected, eventCursor, compare, allCopies)
        if (!failed && observed == next) return null
        return next.also { pending = it }
    }

    fun targetCursor(): String = targetCursor

    fun showTargetsAfter(cursor: String) {
        targetCursor = cursor
        pending = null
        observed = null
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
        failed = response.optBoolean("copies_read_failed")
        observed = read
        if (status != null && status.toString() == response.toString()) return false
        status = response
        return true
    }
}
