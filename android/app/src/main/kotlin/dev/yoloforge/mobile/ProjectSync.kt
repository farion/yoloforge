package dev.yoloforge.mobile

import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.field
import java.util.Collections
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

/** Projects the Factory's verification receipts, not an inferred Git checkout state. */
internal class ProjectSync
private constructor(
    val state: JSONObject?,
    runners: List<JSONObject>,
    project: String?,
    online: Boolean,
    val requiresInput: Boolean,
    val comparison: JSONObject?,
    val copies: JSONObject?,
    val copiesReadFailed: Boolean,
    runnerCheckouts: List<JSONObject>,
    connectedDesktops: JSONArray? = null,
    val delays: List<SyncDelay> = emptyList(),
) {
    private val connectedIds =
        connectedDesktops?.let { ids ->
            (0 until ids.length()).mapTo(mutableSetOf()) { ids.optString(it) }
        }

    data class Row(
        val id: String,
        val name: String,
        val status: SyncStatus,
        val applied: String,
        val supported: Boolean,
        val pending: Boolean,
        val connected: Boolean,
        val runner: JSONObject?,
    )

    val head = field(state, "head")
    val conflict = (state?.optJSONArray("conflict")?.length() ?: 0) > 0
    val rows: List<Row>
    val summary: SyncStatus
    val orderedCopies =
        IntentFlow(copies)
            .list("entries")
            .sortedWith(
                compareBy<JSONObject> { field(it, "name").lowercase() }
                    .thenBy { field(it, "desktop") }
            )

    constructor(
        snapshot: JSONObject?,
        project: String?,
        online: Boolean,
    ) : this(
        child(child(snapshot, "project_sync"), project),
        IntentFlow(snapshot).list("runners"),
        project,
        online,
        false,
        null,
        null,
        false,
        emptyList(),
    )

    init {
        val blocked = child(state, "blocked")
        val repairs = child(state, "repairs")
        val observed = child(state, "observed")
        val known = LinkedHashMap<String, Row>()
        for (runner in runners) {
            val id = field(runner, "id")
            if (id.isEmpty()) continue
            val capabilities = runner.optJSONArray("capabilities")
            var supported = false
            var merger = false
            if (capabilities != null)
                for (i in 0 until capabilities.length()) {
                    supported = supported || capabilities.optString(i) == CAPABILITY
                    merger = merger || capabilities.optString(i) == "factory-merger-worker-v1"
                }
            if (merger) continue
            val evidence = child(child(runner, "project_sync_status"), project)
            val applied = field(evidence, "applied")
            val connected = online && field(runner, "connection") == "online"
            val syncing = connected && flag(evidence, "syncing")
            val pending = repairs?.has(id) == true
            val failed = conflict || blocked?.has(id) == true
            val status =
                when {
                    !connected -> SyncStatus.OFFLINE
                    syncing -> SyncStatus.RUNNING
                    failed -> SyncStatus.RETRYING
                    pending -> SyncStatus.QUEUED
                    flag(evidence, "confirmed") && head.isNotEmpty() && head == applied ->
                        SyncStatus.CURRENT
                    else -> SyncStatus.UNKNOWN
                }
            known[id] =
                Row(
                    id,
                    runner.optString("name", "Runner"),
                    status,
                    applied,
                    supported,
                    pending,
                    connected,
                    runner,
                )
        }
        // Observations come first, so the first observed path is the fallback when cache is absent.
        for (map in listOfNotNull(observed, blocked, repairs)) for (key in map.keys()) {
            val id = key.substringBefore('/')
            if (id in known) continue
            try {
                UUID.fromString(id)
            } catch (_: IllegalArgumentException) {
                continue
            }
            val last =
                observed?.optString("$id/cache").orEmpty().ifEmpty {
                    if (map === observed && '/' in key) map.optString(key) else ""
                }
            known[id] =
                Row(
                    id,
                    "Runner $id",
                    SyncStatus.OFFLINE,
                    last,
                    false,
                    repairs?.has(id) == true,
                    false,
                    null,
                )
        }
        for (checkout in runnerCheckouts) {
            val id = field(checkout, "runner")
            val row =
                known[id]
                    ?: Row(
                        id,
                        checkout.optString("name", "Runner"),
                        SyncStatus.OFFLINE,
                        "",
                        false,
                        false,
                        false,
                        null,
                    )
            known[id] =
                row.copy(status = checkout.checkoutReport().status(row.status, row.connected))
        }
        rows =
            Collections.unmodifiableList(
                known.values.sortedWith(compareBy<Row> { it.name.lowercase() }.thenBy { it.id })
            )
        summary = summarize(online)
    }

    private fun summarize(online: Boolean): SyncStatus {
        if (!online) return SyncStatus.OFFLINE
        val targets = buildSet {
            integrationStatus()?.let { add(it) }
            for (row in rows) if (row.connected) add(row.status)
            for (copy in orderedCopies) {
                val status = copyStatus(copy, online)
                if (status != SyncStatus.COPY_OFFLINE) add(status)
            }
        }
        return syncSummary(head.isNotEmpty(), conflict, targets)
    }

    fun factoryStatus(online: Boolean): SyncStatus {
        val integration = integrationStatus()
        return when {
            !online -> SyncStatus.OFFLINE
            integration == SyncStatus.RUNNING -> SyncStatus.RUNNING
            conflict -> SyncStatus.RETRYING
            integration != null -> integration
            head.isEmpty() -> SyncStatus.UNKNOWN
            else -> SyncStatus.CURRENT
        }
    }

    fun factoryStand(): String {
        val integration = child(state, "integration")
        val waiting = integration?.optLong("waiting") ?: 0
        return when {
            integration?.optBoolean("working") == true -> "Factory meldet aktive Sync-Verarbeitung."
            waiting > 0 -> "$waiting Sync-Einreichungen bei der Factory eingereiht."
            head.isEmpty() -> "Noch kein Factory-Commit gespeichert."
            else -> "Factory-Commit $head"
        }
    }

    private fun integrationStatus(): SyncStatus? {
        val integration = child(state, "integration") ?: return null
        return when {
            integration.optBoolean("working") -> SyncStatus.RUNNING
            integration.optBoolean("blocked") -> SyncStatus.RETRYING
            integration.optLong("waiting") > 0 -> SyncStatus.INTEGRATION_WAITING
            else -> null
        }
    }

    fun copyStatus(copy: JSONObject, online: Boolean): SyncStatus {
        val connected =
            connectedIds?.contains(field(copy, "desktop"))
                ?: if (copy.has("connected")) copy.optBoolean("connected")
                else copy.optBoolean("fresh")
        if (!online || !connected) return SyncStatus.COPY_OFFLINE
        return when (field(copy, "phase")) {
            "syncing" -> SyncStatus.RUNNING
            "unavailable" -> SyncStatus.UNAVAILABLE
            "local_changes" ->
                if (copy.isNull("auto_submit_at_ms")) SyncStatus.LOCAL_CHANGES
                else SyncStatus.AUTO_SUBMIT
            "waiting" -> SyncStatus.CHECKOUT_WAITING
            else ->
                if (field(copy, "commit").isNotEmpty() && head == field(copy, "commit"))
                    SyncStatus.CURRENT
                else SyncStatus.LOCAL_BEHIND
        }
    }

    fun distance(commit: String, comparison: JSONObject?): String {
        if (commit.isEmpty()) return "Kein Stand zum Vergleichen"
        if (head.isEmpty() || conflict) return "Kein Factory-Referenzstand"
        if (head == commit) return "Aktuell"
        val distance =
            if (head == field(comparison, "head")) child(child(comparison, "distances"), commit)
            else null
        if (distance == null) {
            val observation =
                if (head == field(comparison, "head"))
                    field(child(comparison, "observations"), commit)
                else ""
            if (observation == "failed") {
                val error = field(child(comparison, "errors"), commit)
                return error.ifEmpty { "Git-Abstandsberechnung fehlgeschlagen" }
            }
            return if (observation == "running") "Berechne Git-Abstand"
            else "Kein Git-Abstand vorhanden"
        }
        val ahead = distance.optLong("ahead")
        val behind = distance.optLong("behind")
        if (ahead == 0L) return if (behind == 1L) "1 Commit zurück" else "$behind Commits zurück"
        return if (behind == 0L) "Voraus: $ahead" else "Abgezweigt: +$ahead / −$behind"
    }

    fun repairInProgress() =
        rows.any { it.pending && it.status in listOf(SyncStatus.RUNNING, SyncStatus.QUEUED) }

    fun targets(): MutableList<Row> =
        rows
            .filter {
                it.connected && it.status != SyncStatus.CURRENT && !it.pending && it.supported
            }
            .toMutableList()

    fun revision() = state?.optLong("revision", -1) ?: -1L

    fun delaysForDesktop(id: String): List<SyncDelay> = delays.filter { it.source == "desktop/$id" }

    fun delaysForRunner(id: String): List<SyncDelay> = delays.filter { it.source == "personal/$id" }

    companion object {
        const val CAPABILITY = "project-sync-repair-v1"
        const val STATUS_CAPABILITY = "project-sync-status-v1"
        const val TARGETS_CAPABILITY = "project-sync-targets-v1"
        const val REMOVE_TARGET_CAPABILITY = "project-sync-remove-target-v1"

        fun runnerCheckoutPath(project: String, runner: String) =
            "/v1/projects/${UUID.fromString(project)}/runner-checkouts/${UUID.fromString(runner)}/integrate"

        fun targetRemovalPath(project: String, desktop: String) =
            "/v1/projects/${UUID.fromString(project)}/local-targets/${UUID.fromString(desktop)}"

        fun targetRemoval(method: String?, path: String): Boolean {
            if (method != "DELETE") return false
            val parts = path.split('/')
            if (
                parts.size != 6 ||
                    parts[1] != "v1" ||
                    parts[2] != "projects" ||
                    parts[4] != "local-targets"
            )
                return false
            return try {
                path == targetRemovalPath(parts[3], parts[5])
            } catch (_: IllegalArgumentException) {
                false
            }
        }

        fun fromStatus(
            response: JSONObject?,
            project: String?,
            online: Boolean,
            connectedDesktops: JSONArray? = null,
        ) =
            ProjectSync(
                child(response, "state"),
                IntentFlow(response).list("runners"),
                project,
                online,
                flag(response, "requires_input"),
                child(response, "comparison"),
                child(response, "copies"),
                flag(response, "copies_read_failed"),
                IntentFlow(response).list("runner_checkouts"),
                connectedDesktops,
                IntentFlow(response).list("delays").map {
                    SyncDelay(
                        field(it, "source"),
                        field(it, "integration"),
                        field(it, "command").takeIf { value -> value.isNotEmpty() },
                        field(it, "blocker"),
                        if (it.isNull("retry_at_ms")) null else it.optLong("retry_at_ms"),
                    )
                },
            )

        private fun flag(value: JSONObject?, name: String) = value?.optBoolean(name) == true
    }
}
