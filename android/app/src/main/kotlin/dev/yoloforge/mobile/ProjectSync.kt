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
    private val connectedDesktops: JSONArray? = null,
) {
    enum class Status(val label: String) {
        NEEDS_INPUT("Nutzeraktion für Sync erforderlich"),
        RETRYING("Synchronisation blockiert"),
        RUNNING("Sync läuft"),
        CURRENT("Synchron"),
        OFFLINE("Offline · Warte auf Verbindung"),
        COPY_OFFLINE("Warte auf Sync · GUI offline"),
        QUEUED("Warte auf Runner-Start"),
        UNKNOWN("Kein Sync-Status vorhanden"),
        LOCAL_CHANGES("Lokale Änderungen vorhanden"),
        AUTO_SUBMIT("Lokale Änderungen vorhanden"),
        LOCAL_BEHIND("Lokale Kopie nicht synchron"),
        CHECK_FAILED("Integrationsprüfung fehlgeschlagen"),
        INTEGRATION_WAITING("Warte auf Integration"),
        CONNECTION_WAITING("Warte auf Verbindung"),
        UNAVAILABLE("Lokale Kopie nicht verfügbar"),
        CHECKOUT_WAITING("Warte auf Git-Rückmeldung"),
        CHECKOUT_CHANGES("Lokale Änderungen vorhanden"),
        CHECKOUT_OFFLINE("Synchronisation wartet auf Runner-Verbindung");

        fun runnerLabel() = if (this == OFFLINE || this == CHECKOUT_OFFLINE) "Offline" else label

        fun color(): Int =
            when (this) {
                CURRENT -> GREEN
                AUTO_SUBMIT,
                RUNNING,
                QUEUED,
                LOCAL_BEHIND,
                INTEGRATION_WAITING,
                CHECKOUT_WAITING,
                CONNECTION_WAITING -> BLUE
                RETRYING,
                UNAVAILABLE,
                CHECK_FAILED -> RED
                LOCAL_CHANGES,
                CHECKOUT_CHANGES -> AMBER
                NEEDS_INPUT -> PURPLE
                UNKNOWN,
                COPY_OFFLINE,
                OFFLINE,
                CHECKOUT_OFFLINE -> MUTED
            }

        fun icon() =
            when (this) {
                LOCAL_CHANGES,
                CHECKOUT_CHANGES,
                AUTO_SUBMIT -> R.drawable.ic_box_arrow_up
                CHECKOUT_WAITING,
                CHECKOUT_OFFLINE,
                QUEUED,
                INTEGRATION_WAITING,
                LOCAL_BEHIND,
                CONNECTION_WAITING -> R.drawable.ic_clock
                else -> statusIcon(color())
            }
    }

    data class Row(
        val id: String,
        val name: String,
        val status: Status,
        val applied: String,
        val supported: Boolean,
        val pending: Boolean,
        val connected: Boolean,
        val runner: JSONObject?,
    )

    val head = field(state, "head")
    val conflict = (state?.optJSONArray("conflict")?.length() ?: 0) > 0
    val rows: List<Row>
    val summary: Status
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
                    !connected -> Status.OFFLINE
                    syncing -> Status.RUNNING
                    failed -> Status.RETRYING
                    pending -> Status.QUEUED
                    flag(evidence, "confirmed") && head.isNotEmpty() && head == applied ->
                        Status.CURRENT
                    else -> Status.UNKNOWN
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
        for (map in listOfNotNull(observed, blocked, repairs)) for (key in map.keys()) {
            val id = key.substringBefore('/')
            try {
                UUID.fromString(id)
            } catch (_: IllegalArgumentException) {
                continue
            }
            val last =
                observed?.optString("$id/cache").orEmpty().ifEmpty {
                    observed
                        ?.keys()
                        ?.asSequence()
                        ?.firstOrNull { it.startsWith("$id/") }
                        ?.let { observed.optString(it) }
                        .orEmpty()
                }
            known.putIfAbsent(
                id,
                Row(
                    id,
                    "Runner $id",
                    Status.OFFLINE,
                    last,
                    false,
                    repairs?.has(id) == true,
                    false,
                    null,
                ),
            )
        }
        for (checkout in runnerCheckouts) {
            val id = field(checkout, "runner")
            val row =
                known[id]
                    ?: Row(
                        id,
                        checkout.optString("name", "Runner"),
                        Status.OFFLINE,
                        "",
                        false,
                        false,
                        false,
                        null,
                    )
            known[id] = row.copy(status = checkoutStatus(row.status, checkout, row.connected))
        }
        rows =
            Collections.unmodifiableList(
                known.values.sortedWith(compareBy<Row> { it.name.lowercase() }.thenBy { it.id })
            )
        summary = summarize(online)
    }

    private fun summarize(online: Boolean): Status {
        if (!online) return Status.OFFLINE
        // Candidate validation and its repairs belong to the Integrator, not
        // synchronization of the confirmed reference and registered checkouts.
        val copyStatuses = orderedCopies.map { copyStatus(it, online) }
        return when {
            rows.any { it.status == Status.RUNNING } || Status.RUNNING in copyStatuses ->
                Status.RUNNING
            conflict ||
                rows.any { it.status in listOf(Status.RETRYING, Status.UNAVAILABLE) } ||
                Status.UNAVAILABLE in copyStatuses -> Status.RETRYING
            rows.any { it.status == Status.CONNECTION_WAITING } -> Status.CONNECTION_WAITING
            rows.any { it.connected && it.status == Status.QUEUED } -> Status.QUEUED
            // A concrete pending upload is more informative than a passive checkout wait.
            Status.LOCAL_CHANGES in copyStatuses ||
                rows.any { it.status == Status.CHECKOUT_CHANGES } -> Status.LOCAL_CHANGES
            Status.AUTO_SUBMIT in copyStatuses || rows.any { it.status == Status.AUTO_SUBMIT } ->
                Status.AUTO_SUBMIT
            Status.CHECKOUT_WAITING in copyStatuses ||
                rows.any { it.status == Status.CHECKOUT_WAITING } -> Status.CHECKOUT_WAITING
            rows.any { it.connected && it.status == Status.UNKNOWN } -> Status.UNKNOWN
            Status.LOCAL_BEHIND in copyStatuses -> Status.LOCAL_BEHIND
            head.isNotEmpty() && rows.filter { it.connected }.all { it.status == Status.CURRENT } ->
                Status.CURRENT
            else -> Status.UNKNOWN
        }
    }

    private fun checkStatus(): Status? {
        val check = child(child(state, "integration"), "check")
        val phase = field(check, "state")
        val repair = field(check, "repair_state")
        return when {
            phase == "running" -> Status.RUNNING
            phase in listOf("failed", "script_error") ->
                when (repair) {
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
        return listOf(
            "Integrationsprüfung #${check.optLong("integration")} fehlgeschlagen (Exitcode ${field(check, "exit_code").ifEmpty { "—" }}).",
            checkStatus()!!.label,
        )
    }

    fun factoryStatus(online: Boolean) =
        when {
            !online -> Status.OFFLINE
            conflict -> Status.RETRYING
            head.isEmpty() -> Status.UNKNOWN
            else -> Status.CURRENT
        }

    fun copyStatus(copy: JSONObject, online: Boolean): Status {
        val connected =
            connectedDesktops?.let { desktops ->
                (0 until desktops.length()).any { desktops.optString(it) == field(copy, "desktop") }
            }
                ?: if (copy.has("connected")) copy.optBoolean("connected")
                else copy.optBoolean("fresh")
        if (!online || !connected) return Status.COPY_OFFLINE
        return when (field(copy, "phase")) {
            "syncing" -> Status.RUNNING
            "unavailable" -> Status.UNAVAILABLE
            "local_changes" ->
                if (copy.isNull("auto_submit_at_ms")) Status.LOCAL_CHANGES else Status.AUTO_SUBMIT
            "waiting" -> Status.CHECKOUT_WAITING
            else ->
                if (field(copy, "commit").isNotEmpty() && head == field(copy, "commit"))
                    Status.CURRENT
                else Status.LOCAL_BEHIND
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
        rows.any { it.pending && it.status in listOf(Status.RUNNING, Status.QUEUED) }

    fun targets(): MutableList<Row> =
        rows
            .filter { it.connected && it.status != Status.CURRENT && !it.pending && it.supported }
            .toMutableList()

    fun revision() = state?.optLong("revision", -1) ?: -1L

    companion object {
        const val CAPABILITY = "project-sync-repair-v1"
        const val STATUS_CAPABILITY = "project-sync-status-v1"
        const val TARGETS_CAPABILITY = "project-sync-targets-v1"
        const val REMOVE_TARGET_CAPABILITY = "project-sync-remove-target-v1"

        fun runnerCheckoutPath(project: String, runner: String) =
            "/v1/projects/${UUID.fromString(project)}/runner-checkouts/${UUID.fromString(runner)}/integrate"

        fun runnerCheckoutStatus(checkout: JSONObject): Status =
            when {
                field(checkout, "phase") == "waiting" && field(checkout, "error").isNotEmpty() ->
                    Status.CONNECTION_WAITING
                field(checkout, "error").isNotEmpty() -> Status.UNAVAILABLE
                field(checkout, "phase") == "local_changes" ->
                    if (checkout.isNull("auto_submit_at_ms")) Status.CHECKOUT_CHANGES
                    else Status.AUTO_SUBMIT
                field(checkout, "phase") == "current" -> Status.CURRENT
                field(checkout, "phase") == "syncing" -> Status.RUNNING
                field(checkout, "phase") == "unavailable" -> Status.UNAVAILABLE
                else -> Status.CHECKOUT_WAITING
            }

        fun checkoutStatus(base: Status?, checkout: JSONObject, connected: Boolean): Status =
            when {
                !connected -> Status.CHECKOUT_OFFLINE
                base != Status.RETRYING &&
                    field(checkout, "phase") == "waiting" &&
                    field(checkout, "error").isNotEmpty() -> Status.CONNECTION_WAITING
                field(checkout, "error").isNotEmpty() || base == Status.RETRYING -> Status.RETRYING
                base == Status.RUNNING || field(checkout, "phase") == "syncing" -> Status.RUNNING
                base == Status.QUEUED || field(checkout, "request").isNotEmpty() -> Status.QUEUED
                else ->
                    runnerCheckoutStatus(checkout).let {
                        if (it == Status.CURRENT) base ?: it else it
                    }
            }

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
            )

        private fun flag(value: JSONObject?, name: String) = value?.optBoolean(name) == true
    }
}
