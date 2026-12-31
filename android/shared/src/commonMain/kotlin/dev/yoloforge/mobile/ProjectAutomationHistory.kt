package dev.yoloforge.mobile

/** Ordering fields common to Factory and OpenCode rows. The caller retains the original payload. */
interface AutomationHistoryRow {
    val kind: String
    val time: Long
    val sequence: Long
    val identity: String
    val release: String?
    val integration: Long?
}

object ProjectAutomationHistory {
    private val repairActions = setOf("repair_product", "repair_scripts", "repair_integration")

    private val byChronology =
        compareBy<AutomationHistoryRow> { it.time }
            .thenBy {
                when (it.kind) {
                    "handoffs",
                    "intent_log" -> 1
                    "validation_handoff" -> 3
                    else -> 2
                }
            }
            .thenBy { it.sequence }
            .thenBy {
                when (it.kind) {
                    "git_operations" -> 0
                    "integration_events" -> 1
                    "validations" -> 3
                    "validation_handoff" -> 4
                    "handoffs" -> 5
                    "history" -> 6
                    else -> 7
                }
            }
            .thenBy { it.identity }

    fun sort(rows: MutableList<out AutomationHistoryRow>) {
        rows.sortWith(byChronology)
    }

    fun <T : AutomationHistoryRow> merger(rows: List<T>): MutableList<T> {
        val releases = rows.mapNotNullTo(hashSetOf()) { it.release }
        return rows
            .filterTo(mutableListOf()) { it.kind != "history" || it.identity in releases }
            .also(::sort)
    }

    fun <T : AutomationHistoryRow> engineer(rows: List<T>): MutableList<T> {
        val releases = rows.mapNotNullTo(hashSetOf(), ::projectRelease)
        return rows
            .filterTo(mutableListOf()) {
                if (it.kind == "history") it.identity in releases else projectRelease(it) != null
            }
            .also(::sort)
    }

    private fun projectRelease(row: AutomationHistoryRow): String? =
        row.release.takeIf { row.integration == null }

    fun validationFailed(state: String): Boolean = state == "failed" || state == "script_error"

    fun validationHandsOff(state: String, action: String): Boolean =
        validationFailed(state) && action in repairActions

    fun releaseHandoff(reason: String, release: String?): String? =
        release?.takeIf { reason == "engineer_release" }

    fun taskKey(kind: String, step: String, integration: Long?, batch: Long?): String =
        when {
            integration != null -> "integration/$integration"
            kind != "git_operations" -> "step/$step"
            batch != null -> "git-batch/$batch"
            else -> "sync/legacy"
        }
}
