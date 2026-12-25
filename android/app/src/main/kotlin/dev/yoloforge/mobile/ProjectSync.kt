package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.PURPLE
import dev.yoloforge.mobile.FactoryStyle.RED
import dev.yoloforge.mobile.FactoryStyle.label
import dev.yoloforge.mobile.FactoryStyle.statusIcon
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.field
import java.util.Collections
import java.util.UUID
import org.json.JSONObject

/** Projects the Factory's verification receipts, not an inferred Git checkout state. */
internal class ProjectSync private constructor(
    @JvmField val state: JSONObject?, runners: List<JSONObject>, project: String?, online: Boolean,
    @JvmField val requiresInput: Boolean, @JvmField val comparison: JSONObject?,
    @JvmField val copies: JSONObject?, @JvmField val copiesReadFailed: Boolean,
) {
    enum class Status(@JvmField val label: String) {
        NEEDS_INPUT("Nutzeraktion für Sync erforderlich"), RETRYING("Synchronisation blockiert"),
        RUNNING("Sync läuft"), CURRENT("Synchron"), OFFLINE("Offline · Warte auf Verbindung"),
        COPY_OFFLINE("Warte auf Sync · GUI offline"),
        QUEUED("Warte auf Runner-Start"), UNKNOWN("Kein Sync-Status vorhanden"),
        LOCAL_CHANGES("Lokale Änderungen vorhanden"), LOCAL_BEHIND("Lokale Kopie nicht synchron"),
        CHECK_FAILED("Integrationsprüfung fehlgeschlagen"), INTEGRATION_WAITING("Warte auf Integration"),
        UNAVAILABLE("Lokale Kopie nicht verfügbar"),
        CHECKOUT_WAITING("Warte auf Integration"), CHECKOUT_CHANGES("Lokale Änderungen vorhanden"),
        CHECKOUT_OFFLINE("Synchronisation wartet auf Runner-Verbindung");

        fun runnerLabel() = if (this == OFFLINE || this == CHECKOUT_OFFLINE) "Offline" else label
        fun color(): Int = when (this) {
            CURRENT -> GREEN
            RUNNING -> BLUE
            RETRYING, UNAVAILABLE, CHECK_FAILED -> RED
            QUEUED, LOCAL_BEHIND, LOCAL_CHANGES, INTEGRATION_WAITING, CHECKOUT_CHANGES, CHECKOUT_WAITING -> AMBER
            NEEDS_INPUT -> PURPLE
            UNKNOWN, COPY_OFFLINE, OFFLINE, CHECKOUT_OFFLINE -> MUTED
        }
        fun icon() = when (this) {
            LOCAL_CHANGES, CHECKOUT_CHANGES -> R.drawable.ic_box_arrow_up
            CHECKOUT_WAITING, CHECKOUT_OFFLINE, QUEUED, INTEGRATION_WAITING -> R.drawable.ic_clock
            else -> statusIcon(color())
        }
    }

    data class Row(
        val id: String, val name: String, val status: Status, val applied: String,
        val supported: Boolean, val pending: Boolean, val connected: Boolean, val runner: JSONObject?,
    ) {
        fun id() = id
        fun name() = name
        fun status() = status
        fun applied() = applied
        fun supported() = supported
        fun pending() = pending
        fun connected() = connected
        fun runner() = runner
    }

    @JvmField val head = field(state, "head")
    @JvmField val conflict = (state?.optJSONArray("conflict")?.length() ?: 0) > 0
    @JvmField val rows: List<Row>
    @JvmField val summary: Status

    constructor(snapshot: JSONObject?, project: String?, online: Boolean) :
        this(child(child(snapshot, "project_sync"), project), IntentFlow(snapshot).list("runners"),
            project, online, false, null, null, false)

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
            if (capabilities != null) for (i in 0 until capabilities.length()) {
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
            val status = when {
                !connected -> Status.OFFLINE
                syncing -> Status.RUNNING
                failed -> Status.RETRYING
                pending -> Status.QUEUED
                flag(evidence, "confirmed") && head.isNotEmpty() && head == applied -> Status.CURRENT
                else -> Status.UNKNOWN
            }
            known[id] = Row(id, runner.optString("name", "Runner"), status, applied, supported, pending, connected, runner)
        }
        for (map in listOfNotNull(observed, blocked, repairs)) for (key in map.keys()) {
            val id = key.substringBefore('/')
            try { UUID.fromString(id) } catch (_: IllegalArgumentException) { continue }
            val last = observed?.optString("$id/cache").orEmpty().ifEmpty {
                observed?.keys()?.asSequence()?.firstOrNull { it.startsWith("$id/") }
                    ?.let { observed.optString(it) }.orEmpty()
            }
            known.putIfAbsent(id, Row(id, "Runner $id", Status.OFFLINE, last, false, repairs?.has(id) == true, false, null))
        }
        rows = Collections.unmodifiableList(known.values.sortedWith(compareBy<Row> { it.name }.thenBy { it.id }))
        summary = summarize(online)
    }

    private fun summarize(online: Boolean): Status {
        if (!online) return Status.OFFLINE
        if (!conflict && rows.none { it.status == Status.RETRYING }) {
            checkStatus()?.let { return if (requiresInput) Status.NEEDS_INPUT else it }
        }
        // General Integrator jobs are independent of candidate validation.
        val copies = child(state, "local_targets")
        return when {
            flag(copies, "blocked") -> Status.NEEDS_INPUT
            flag(copies, "working") || rows.any { it.status == Status.RUNNING } -> Status.RUNNING
            conflict || rows.any { it.status == Status.RETRYING } -> Status.RETRYING
            rows.any { it.connected && it.status == Status.QUEUED } -> Status.QUEUED
            // A concrete pending upload is more informative than a passive checkout wait.
            flag(copies, "local_changes") -> Status.LOCAL_CHANGES
            rows.any { it.connected && it.status == Status.UNKNOWN } -> Status.UNKNOWN
            (copies?.optLong("waiting") ?: 0) > 0 -> Status.LOCAL_BEHIND
            head.isNotEmpty() && rows.filter { it.connected }.all { it.status == Status.CURRENT } -> Status.CURRENT
            else -> Status.UNKNOWN
        }
    }

    private fun checkStatus(): Status? {
        val check = child(child(state, "integration"), "check")
        val phase = field(check, "state")
        val repair = field(check, "repair_state")
        return when {
            phase == "running" -> Status.RUNNING
            phase in listOf("failed", "script_error") -> when (repair) {
                "accepted" -> Status.RUNNING
                "pending" -> Status.INTEGRATION_WAITING
                else -> Status.CHECK_FAILED
            }
            phase == "queued" -> Status.INTEGRATION_WAITING
            else -> null
        }
    }

    fun validationMessages(): List<String> {
        val check = child(child(state, "integration"), "check") ?: return emptyList()
        if (field(check, "state") !in listOf("failed", "script_error")) return emptyList()
        return listOf("Integrationsprüfung #${check.optLong("integration")} fehlgeschlagen (Exitcode ${field(check, "exit_code").ifEmpty { "—" }}).",
            checkStatus()!!.label)
    }

    fun factoryStatus(online: Boolean) = when {
        !online -> Status.OFFLINE
        conflict -> Status.RETRYING
        head.isEmpty() -> Status.UNKNOWN
        else -> Status.CURRENT
    }

    fun copyStatus(copy: JSONObject, online: Boolean): Status {
        if (!online || !copy.optBoolean("fresh")) return Status.COPY_OFFLINE
        return when (field(copy, "phase")) {
            "syncing" -> Status.RUNNING
            "unavailable" -> Status.UNAVAILABLE
            "local_changes" -> Status.LOCAL_CHANGES
            "waiting" -> if (field(copy, "commit").isNotEmpty()) Status.INTEGRATION_WAITING else Status.QUEUED
            else -> if (field(copy, "commit").isNotEmpty() && head == field(copy, "commit"))
                Status.CURRENT else Status.QUEUED
        }
    }

    fun distance(commit: String, comparison: JSONObject?): String {
        if (commit.isEmpty()) return "Kein Stand zum Vergleichen"
        if (head.isEmpty() || conflict) return "Kein Factory-Referenzstand"
        if (head == commit) return "Aktuell"
        val distance = if (head == field(comparison, "head")) child(child(comparison, "distances"), commit) else null
        if (distance == null) {
            val observation = if (head == field(comparison, "head")) field(child(comparison, "observations"), commit) else ""
            if (observation == "failed") {
                val error = field(child(comparison, "errors"), commit)
                return error.ifEmpty { "Git-Abstandsberechnung fehlgeschlagen" }
            }
            return if (observation == "running") "Berechne Git-Abstand" else "Kein Git-Abstand vorhanden"
        }
        val ahead = distance.optLong("ahead")
        val behind = distance.optLong("behind")
        if (ahead == 0L) return if (behind == 1L) "1 Commit zurück" else "$behind Commits zurück"
        return if (behind == 0L) "Voraus: $ahead" else "Abgezweigt: +$ahead / −$behind"
    }

    fun repairInProgress() = rows.any { it.pending && it.status in listOf(Status.RUNNING, Status.QUEUED) }
    fun targets(): MutableList<Row> = rows.filter { it.connected && it.status != Status.CURRENT && !it.pending && it.supported }.toMutableList()
    fun revision() = state?.optLong("revision", -1) ?: -1L

    companion object {
        const val CAPABILITY = "project-sync-repair-v1"
        const val STATUS_CAPABILITY = "project-sync-status-v1"
        const val TARGETS_CAPABILITY = "project-sync-targets-v1"
        const val REMOVE_TARGET_CAPABILITY = "project-sync-remove-target-v1"

        @JvmStatic fun runnerCheckoutPath(project: String, runner: String) =
            "/v1/projects/${UUID.fromString(project)}/runner-checkouts/${UUID.fromString(runner)}/integrate"

        @JvmStatic fun runnerCheckoutStatus(checkout: JSONObject): Status = when {
            field(checkout, "error").isNotEmpty() -> Status.UNAVAILABLE
            field(checkout, "phase") == "local_changes" -> Status.CHECKOUT_CHANGES
            field(checkout, "phase") == "current" -> Status.CURRENT
            field(checkout, "phase") == "syncing" -> Status.RUNNING
            field(checkout, "phase") == "unavailable" -> Status.UNAVAILABLE
            else -> Status.CHECKOUT_WAITING
        }

        @JvmStatic fun targetRemovalPath(project: String, desktop: String) =
            "/v1/projects/${UUID.fromString(project)}/local-targets/${UUID.fromString(desktop)}"

        @JvmStatic fun targetRemoval(method: String?, path: String): Boolean {
            if (method != "DELETE") return false
            val parts = path.split('/')
            if (parts.size != 6 || parts[1] != "v1" || parts[2] != "projects" || parts[4] != "local-targets") return false
            return try { path == targetRemovalPath(parts[3], parts[5]) } catch (_: IllegalArgumentException) { false }
        }

        @JvmStatic fun fromStatus(response: JSONObject?, project: String?, online: Boolean) =
            ProjectSync(child(response, "state"), IntentFlow(response).list("runners"), project, online,
                flag(response, "requires_input"), child(response, "comparison"), child(response, "copies"),
                flag(response, "copies_read_failed"))

        private fun flag(value: JSONObject?, name: String) = value?.optBoolean(name) == true
    }
}
