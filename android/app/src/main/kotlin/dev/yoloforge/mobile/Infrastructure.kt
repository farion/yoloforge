package dev.yoloforge.mobile

import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.Api.ViewReader
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.util.Locale
import java.util.function.Function
import java.util.function.Predicate
import kotlin.math.max

/** Information from the same snapshot and client observations as the desktop topology.  */
internal object Infrastructure {
    const val OPENCODE_READ_NOTICE: String =
        "Der Runner kann gerade keine Session-Daten von OpenCode abrufen und versucht es automatisch erneut."
    const val RESULT_DELIVERY_PENDING: String = "Ergebnisübertragung ausstehend"
    const val RESULT_DELIVERY_NOTICE: String =
        "Ergebnis lokal gespeichert. Die Übertragung an die Factory wird automatisch erneut versucht. Andere Aufträge können weiterlaufen."

    @Throws(Exception::class)
    @JvmStatic
    fun readClients(client: Api): MutableList<JSONObject> {
        try {
            return IntentFlow.Companion.records(client.array("/v1/desktop/clients"))
        } catch (failure: HttpFailure) {
            if (failure.status == 404 || failure.status == 405) return mutableListOf<JSONObject>() // Older Factories have no client registry.

            throw failure
        }
    }

    @Throws(JSONException::class)
    @JvmStatic
    fun withPresence(snapshot: JSONObject, presence: JSONObject): JSONObject {
        val merged = JSONObject()
        val keys = snapshot.keys()
        while (keys.hasNext()) {
            val key = keys.next()
            if (("runner_activity" != key) && ("runner_work" != key) && ("server_resources" != key) && !key.startsWith(
                    "_legacy_runner_"
                )
            ) merged.put(key, snapshot.get(key))
        }
        val activity = presence.optJSONObject("runner_activity")
        if (activity != null) merged.put("runner_activity", activity)
        val work = presence.optJSONObject("runner_work")
        if (work != null) merged.put("runner_work", work)
        val resources = presence.optJSONObject("server_resources")
        if (resources != null) merged.put("server_resources", resources)
        return merged.put("runners", presence.getJSONArray("runners"))
    }

    @Throws(Exception::class)
    @JvmStatic
    fun observePresence(
        client: Api,
        snapshot: JSONObject?,
        presence: JSONObject?,
        runnerId: String?
    ): JSONObject? {
        if (presence == null && (runnerId == null || snapshot == null || snapshot.optJSONArray("runners") == null)) return null
        val merged = Infrastructure.withPresence(
            snapshot!!,
            (if (presence == null) snapshot else presence)
        )
        if (runnerId != null && needsLegacyWork(merged, runnerId, System.currentTimeMillis())) {
            try {
                merged.put(
                    "_legacy_runner_work",
                    readLegacyWork(
                        runnerId,
                        ViewReader { query: JSONObject? ->
                            client.request(
                                "POST",
                                Api.Companion.VIEW_PATH,
                                query
                            )
                        })
                )
            } catch (cancelled: InterruptedException) {
                throw cancelled
            } catch (failure: Exception) {
                merged.put("_legacy_runner_error", failure.toString())
            }
        }
        return merged
    }

    internal fun running(snapshot: JSONObject, id: String?): Int {
        val activity = snapshot.optJSONObject("runner_activity")
        val counts = if (activity == null) null else activity.optJSONObject(id)
        return if (counts == null) 0 else counts.optInt("running")
    }

    internal fun needsLegacyWork(snapshot: JSONObject, id: String, now: Long): Boolean {
        return snapshot.optJSONObject("runner_work") == null && (running(
            snapshot,
            id
        ) > 0 || snapshot.optJSONObject("runner_activity") == null)
                && IntentFlow.Companion.records(snapshot.optJSONArray("runners")).stream()
            .anyMatch { r: JSONObject? ->
                id == IntentFlow.Companion.field(r, "id")
                        && "online" == IntentFlow.Companion.field(r, "connection") && age(
                    now,
                    r!!.optLong("last_seen_unix_ms")
                ) < 30
            }
    }

    @Throws(Exception::class)
    @JvmStatic
    fun readLegacyWork(runner: String, reader: ViewReader): JSONArray {
        val query = JSONObject().put("view", "infrastructure").put("independent_sync_status", true)
        val work = JSONArray()
        val seen = HashSet<String>()
        var boot: String? = null
        var before = Long.MAX_VALUE
        while (true) {
            if (Thread.currentThread().isInterrupted()) throw InterruptedException()
            val view = reader.read(query)
            val page = view.getJSONObject("snapshot")
            val pageBoot = page.getString("boot_id")
            if (boot != null && boot != pageBoot) throw IOException("Factory wurde neu gestartet.")
            boot = pageBoot
            val flow = IntentFlow(page)
            for (command in flow.list("commands")) {
                if ((runner != IntentFlow.Companion.field(
                        command,
                        "runner_id"
                    )) || ("run_agent" != IntentFlow.Companion.field(
                        command,
                        "kind"
                    )) || ("accepted" != IntentFlow.Companion.field(command, "state"))
                ) continue
                val phase: String = IntentFlow.Companion.phase(command)
                val id = command.getString("id")
                if (!mutableListOf<String>(
                        "",
                        "starting",
                        "running",
                        "finalizing"
                    ).contains(phase) || !trackable(
                        flow,
                        command
                    ) || "finalizing" != phase && IntentFlow.Companion.records(page.optJSONArray("questions"))
                        .stream()
                        .anyMatch { q: JSONObject? ->
                            id == IntentFlow.Companion.field(
                                q,
                                "command_id"
                            ) && MainActivity.questionOpen(q)
                        } || !seen.add(id)
                ) continue
                val projectId: String =
                    IntentFlow.Companion.records(page.optJSONArray("streams")).stream()
                        .filter { s: JSONObject? ->
                            IntentFlow.Companion.field(
                                command,
                                "stream_id"
                            ) == IntentFlow.Companion.field(s, "id")
                        }
                        .map<String> { s: JSONObject? ->
                            IntentFlow.Companion.field(
                                s,
                                "project_id"
                            )
                        }.findFirst().orElse("")
                val project: String =
                    IntentFlow.Companion.records(page.optJSONArray("projects")).stream()
                        .filter { p: JSONObject? ->
                            projectId == IntentFlow.Companion.field(
                                p,
                                "id"
                            )
                        }
                        .map<String> { p: JSONObject? -> IntentFlow.Companion.field(p, "name") }
                        .findFirst().orElse(projectId)
                work.put(
                    JSONObject().put("kind", "run_agent")
                        .put("role", IntentFlow.Companion.role(command))
                        .put("project", project)
                        .put("intent_key", IntentFlow.Companion.field(command, "intent_key"))
                )
            }
            if (view.isNull("next_sequence")) return work
            val next = view.getLong("next_sequence")
            if (next <= 0 || next >= before) throw IOException("Ungültiger Seitenzeiger der Factory.")
            before = next
            query.put("before_sequence", next)
        }
    }

    @JvmStatic
    fun runnerWork(snapshot: JSONObject?, id: String, online: Boolean, now: Long): RunnerWork {
        if (!online) return RunnerWork(mutableListOf<String>("Keine Verbindung zur Factory."))
        val runner: JSONObject? =
            if (snapshot == null) null else IntentFlow.Companion.records(snapshot.optJSONArray("runners"))
                .stream()
                .filter { r: JSONObject? -> id == IntentFlow.Companion.field(r, "id") }.findFirst()
                .orElse(null)
        if (runner == null) return RunnerWork(mutableListOf<String>("Der Runner ist noch nicht verbunden."))
        val age = age(now, runner.optLong("last_seen_unix_ms"))
        if ("unreachable" == IntentFlow.Companion.field(
                runner,
                "connection"
            ) || age >= 60
        ) return RunnerWork(mutableListOf<String>("Runner nicht erreichbar"))
        if ("online" != IntentFlow.Companion.field(
                runner,
                "connection"
            ) || age >= 30
        ) return RunnerWork(mutableListOf<String>("Wartet auf Runner-Rückmeldung"))
        val lines: MutableList<String> = ArrayList<String>()
        val readFailures: MutableList<String> = ArrayList<String>()
        val deliveryFailures: MutableList<String> = ArrayList<String>()
        for (issue in IntentFlow.Companion.records(runner.optJSONArray("issues"))) {
            val message: String = IntentFlow.Companion.field(issue, "message")
            val detail: String = IntentFlow.Companion.field(issue, "operation") + ": " + message
            if (isResultDeliveryIssue(issue)) deliveryFailures.add(detail)
            else if (automaticallyRetried(issue) && (message == "OpenCode read transport unavailable"
                        || message.endsWith(": OpenCode read transport unavailable"))
            ) readFailures.add(detail)
            else if (automaticallyRetried(issue)) lines.add("Automatischer Wiederholungsversuch folgt. · " + detail)
            else lines.add("Fehlerhaft · " + detail)
        }
        if (!deliveryFailures.isEmpty()) lines.add(
            0,
            RESULT_DELIVERY_PENDING + "\n" + RESULT_DELIVERY_NOTICE
        )
        if (!readFailures.isEmpty()) lines.add(0, OPENCODE_READ_NOTICE)
        if (runner.optBoolean("release_running")) lines.add("Release läuft")
        if (syncing(runner)) lines.add("Sync läuft")
        val work = snapshot!!.optJSONObject("runner_work")
        if (work != null) {
            for (row in IntentFlow.Companion.records(work.optJSONArray(id))) lines.add(workLabel(row))
        } else if (Infrastructure.needsLegacyWork(snapshot, id, now)) {
            val fallback = snapshot.optJSONArray("_legacy_runner_work")
            if (fallback != null) {
                for (row in IntentFlow.Companion.records(fallback)) lines.add(workLabel(row))
                if (fallback.length() < Infrastructure.running(
                        snapshot,
                        id
                    ) || (fallback.length() == 0 && snapshot.optJSONObject("runner_activity") == null)
                ) lines.add("Für die vollständige Auftragsliste ist ein Factory-Server-Update erforderlich.")
            } else if (snapshot.has("_legacy_runner_error")) lines.add(
                "Agentenaufträge konnten nicht geladen werden: " + IntentFlow.Companion.field(
                    snapshot,
                    "_legacy_runner_error"
                )
            )
            else lines.add("Laufende Agentenaufträge werden geladen …")
        }
        return RunnerWork(
            if (lines.isEmpty()) mutableListOf<String>("Keine laufenden Tätigkeiten.") else lines,
            readFailures,
            deliveryFailures
        )
    }

    internal fun workLabel(work: JSONObject?): String {
        val kind: String = IntentFlow.Companion.field(work, "kind")
        val label = when (kind) {
            "run_agent" -> when (IntentFlow.Companion.field(work, "role")) {
                "merger", "approved-publication" -> "Integrator"
                "orchestrator", "orchestrator-question", "orchestrator-memory" -> "Orchestrator"
                "memorizer" -> "Memorizer"
                "supervisor" -> "Supervisor"
                "reviewer" -> "Reviewer"
                "implementer" -> "Implementierung"
                "direct" -> "Chat"
                "release-agent" -> "Projekt-Engineer"
                else -> "OpenCode"
            }

            "prepare_workspace" -> "Workspace wird vorbereitet"
            "checkpoint", "review_checkpoint" -> "Arbeitsstand wird gespeichert"
            "integrate_review" -> "Review wird integriert"
            "target_git" -> "Zielbranch wird abgeglichen"
            else -> kind
        }
        val parts: MutableList<String> = ArrayList<String>()
        parts.add(label)
        for (key in mutableListOf<String>("project", "intent_key", "title")) {
            val value: String = IntentFlow.Companion.field(work, key)
            if (!TextPolicy.blank(value)) parts.add(value)
        }
        return java.lang.String.join(" · ", parts)
    }

    internal fun trackable(flow: IntentFlow, command: JSONObject): Boolean {
        val id: String = IntentFlow.Companion.field(command, "id")
        val root: String = IntentFlow.Companion.root(command)
        val streamId: String = IntentFlow.Companion.field(command, "stream_id")
        val stream = flow.find("streams", streamId)
        return ("check_open_code" != IntentFlow.Companion.field(command, "kind")) &&
                flow.list("session_closures").stream().noneMatch { c: JSONObject? ->
                    root == IntentFlow.Companion.field(
                        c,
                        "root_command_id"
                    )
                } &&
                flow.list("runtime_terminations").stream().noneMatch { t: JSONObject? ->
                    id == IntentFlow.Companion.field(
                        t,
                        "command_id"
                    )
                } &&
                flow.list("controls").stream().noneMatch { c: JSONObject? ->
                    streamId == IntentFlow.Companion.field(
                        c,
                        "stream_id"
                    ) && "released" != IntentFlow.Companion.field(c, "state")
                } &&
                (stream == null || (!stream.has("runner_id") || IntentFlow.Companion.field(
                    stream,
                    "runner_id"
                ) == IntentFlow.Companion.field(command, "runner_id")) &&
                        stream.optLong("ownership_epoch") == command.optLong("ownership_epoch")) &&
                ("run_agent" != IntentFlow.Companion.field(command, "kind") || flow.list("commands")
                    .stream().noneMatch { c: JSONObject? ->
                        "run_agent" == IntentFlow.Companion.field(
                            c,
                            "kind"
                        ) && root == IntentFlow.Companion.root(c) && c!!.optLong("created_unix_ms") > command.optLong(
                            "created_unix_ms"
                        )
                    })
    }

    @JvmStatic
    fun nodes(
        snapshot: JSONObject?, clients: List<JSONObject>, base: String, connection: String?,
        connectionColor: Int, online: Boolean, internet: Boolean, now: Long
    ): MutableList<Node> {
        var snapshot = snapshot
        if (snapshot == null) snapshot = JSONObject()
        val protocol = snapshot.optInt("protocol_version", -1)
        val flow = IntentFlow(snapshot)
        val total = Activity()
        val perRunner: MutableMap<String, Activity> = HashMap<String, Activity>()
        val observed = snapshot.optJSONObject("runner_activity")
        if (observed != null) {
            val ids = observed.keys()
            while (ids.hasNext()) {
                val id: String? = ids.next()
                val counts = observed.optJSONObject(id)
                if (counts == null) {
                    continue
                }
                val activity = Activity()
                activity.active = counts.optInt("running")
                activity.waiting = counts.optInt("waiting")
                activity.queued = counts.optInt("queued")
                perRunner.put(id!!, activity)
                total.active += activity.active
                total.waiting += activity.waiting
                total.queued += activity.queued
            }
        } else {
            val questions: MutableMap<String, Boolean> = HashMap<String, Boolean>()
            for (question in IntentFlow.Companion.records(snapshot.optJSONArray("questions"))) questions.merge(
                IntentFlow.Companion.field(question, "command_id"),
                MainActivity.questionOpen(question)
            ) { a, b -> a || b }
            for (command in IntentFlow.Companion.records(snapshot.optJSONArray("commands"))) {
                val state: String = IntentFlow.Companion.field(command, "state")
                if ("pending" != state && "accepted" != state) continue
                if (!trackable(flow, command)) continue
                val phase: String = IntentFlow.Companion.phase(command)
                val waiting = "accepted" == state && mutableListOf<String>(
                    "",
                    "starting",
                    "running",
                    "waiting_input"
                ).contains(phase)
                        && questions.getOrDefault(IntentFlow.Companion.field(command, "id"), false)
                if ("accepted" == state && !waiting && !mutableListOf<String>(
                        "",
                        "starting",
                        "running",
                        "finalizing"
                    ).contains(phase)
                ) continue
                total.add(state, waiting)
                perRunner.computeIfAbsent(
                    dev.yoloforge.mobile.IntentFlow.Companion.field(
                        command,
                        "runner_id"
                    )
                ) { id: String? -> dev.yoloforge.mobile.Infrastructure.Activity() }!!
                    .add(state, waiting)
            }
        }

        val result: MutableList<Node> = ArrayList<Node>()
        result.add(
            Node(
                Kind.SERVER,
                "Factory-Server",
                R.drawable.ic_hard_drives,
                connection!!,
                connectionColor,
                connectionColor,
                resourceFacts(
                    java.util.List.of<String>(
                        base,
                        version(IntentFlow.Companion.field(snapshot, "server_version"), protocol),
                        compatibility(protocol, Api.Companion.PROTOCOL_VERSION, online),
                        total.text()
                    ),
                    snapshot.optJSONObject("server_resources"), online
                ),
                0,
                false,
                "",
                if (online && total.hasCommands()) total.text() else ""
            )
        )
        var self: JSONObject? = null
        for (client in clients) {
            if (IntentFlow.Companion.field(client, "id").endsWith(":" + Api.Companion.CLIENT_ID)) {
                self = client
                break
            }
        }
        result.add(client(self, true, protocol, online, internet, now))
        clients.stream().filter { client: JSONObject? ->
            !IntentFlow.Companion.field(client, "id").endsWith(":" + Api.Companion.CLIENT_ID)
        }
            .sorted(
                Comparator.comparing<JSONObject, String>(Function { client: JSONObject? ->
                    IntentFlow.Companion.field(
                        client,
                        "name"
                    )
                })
                    .thenComparing<String>(Function { client: JSONObject? ->
                        IntentFlow.Companion.field(
                            client,
                            "id"
                        )
                    })
            )
            .forEach { client: JSONObject? ->
                result.add(
                    client(
                        client,
                        false,
                        protocol,
                        online,
                        false,
                        now
                    )
                )
            }
        val runners: MutableList<JSONObject> =
            IntentFlow.Companion.records(snapshot.optJSONArray("runners"))
        // Mirror the desktop's server-hosted runner priority without disturbing order within a group.
        runners.sortWith(Comparator.comparing<JSONObject, Boolean>(Function { runner: JSONObject? ->
            "server" != IntentFlow.Companion.field(
                runner,
                "location"
            )
        }))
        for (runner in runners) result.add(
            runner(
                runner,
                perRunner.get(IntentFlow.Companion.field(runner, "id")),
                online,
                now
            )
        )
        return result
    }

    internal fun client(
        client: JSONObject?,
        self: Boolean,
        serverProtocol: Int,
        online: Boolean,
        internet: Boolean,
        now: Long
    ): Node {
        val observed = if (client == null) 0 else client.optLong("observed_unix_ms")
        val fresh = online && age(now, observed) < 30
        val protocol =
            if (self) Api.Companion.PROTOCOL_VERSION else client!!.optInt("protocol_version", -1)
        val name = if (self) "YoloForge Android" else client!!.optString("name", "Client")
        val os: String = IntentFlow.Companion.field(client, "operating_system")
        val title = if ("Desktop" == name && !TextPolicy.blank(os)) name + " (" + os + ")" else name
        val color =
            if (self) (if (online) FactoryStyle.GREEN else FactoryStyle.BLUE) else if (fresh) FactoryStyle.GREEN else FactoryStyle.MUTED
        val link =
            if (!online || !self && !fresh) FactoryStyle.MUTED else (if (serverProtocol >= 0 && protocol >= 0 && serverProtocol != protocol) FactoryStyle.RED else color)
        return Node(
            if (self) Kind.THIS_DEVICE else Kind.CLIENT,
            title,
            if (internet) R.drawable.ic_globe else if ("Desktop" == name) R.drawable.ic_desktop else if (self || "Android" == name) R.drawable.ic_device_mobile else R.drawable.ic_terminal_window,
            if (self) "Dieses Gerät" else if (fresh) "Kürzlich aktiv" else "Kontakt veraltet",
            color,
            link,
            java.util.List.of<String>(
                address(client, fresh),
                version(
                    if (self) BuildConfig.VERSION_NAME else IntentFlow.Companion.field(
                        client,
                        "version"
                    ), protocol
                ),
                compatibility(serverProtocol, protocol, if (self) online else fresh),
                if (internet) "Über Internet verbunden" else ""
            ),
            observed,
            false
        )
    }

    @JvmStatic
    fun runner(runner: JSONObject, online: Boolean, now: Long): Node {
        return runner(runner, null, online, now)
    }

    internal fun syncing(runner: JSONObject): Boolean {
        val aggregate = runner.optJSONObject("project_sync")
        val projects = runner.optJSONObject("project_sync_status")
        if (aggregate != null && aggregate.optBoolean("syncing")) return true
        if (projects != null) {
            var keys = projects.keys()
            while (keys.hasNext()) {
                val state = projects.optJSONObject(keys.next())
                if (state != null && state.optBoolean("syncing")) return true
            }
        }
        return false
    }

    @JvmStatic
    fun isResultDeliveryIssue(issue: JSONObject): Boolean {
        if (issue.has("retrying") && !issue.isNull("retrying") && !issue.optBoolean("retrying")) return false
        val operation: String = IntentFlow.Companion.field(issue, "operation")
        return operation.startsWith("Result delivery ")
                || operation.startsWith("Command ") && IntentFlow.Companion.field(issue, "message")
            .startsWith(
                "Uploading snapshot bundle for command " + operation.substring("Command ".length) + ": "
            )
    }

    @JvmStatic
    fun automaticallyRetried(issue: JSONObject): Boolean {
        if (issue.has("retrying") && !issue.isNull("retrying")) return issue.optBoolean("retrying")
        val message: String = IntentFlow.Companion.field(issue, "message")
        return isResultDeliveryIssue(issue) || IntentFlow.Companion.field(issue, "operation")
            .startsWith("Command ")
                || message == "OpenCode read transport unavailable"
                || message.endsWith(": OpenCode read transport unavailable")
                || mutableListOf<String>(
            "Original input cleanup",
            "Agent session deletion",
            "Direct cleanup",
            "Input file cleanup",
            "Session archive import",
            "Runner maintenance"
        ).contains(IntentFlow.Companion.field(issue, "operation"))
    }

    internal fun runner(runner: JSONObject, activity: Activity?, online: Boolean, now: Long): Node {
        val observed = runner.optLong("last_seen_unix_ms")
        val age = age(now, observed)
        val connection: String = IntentFlow.Companion.field(runner, "connection")
        val fresh = online && "online" == connection && age < 30
        val unreachable = "unreachable" == connection || observed > 0 && age >= 60
        val workspaceError: String =
            IntentFlow.Companion.field(runner.optJSONObject("resources"), "workspace_error")
        val storageBlocked = fresh && !workspaceError.isEmpty()
        val issues: List<JSONObject> =
            IntentFlow.Companion.records(runner.optJSONArray("issues"))
        val faulty =
            fresh && issues.stream().anyMatch { issue: JSONObject -> !automaticallyRetried(issue) }
        val deliveryPending = fresh && issues.stream()
            .anyMatch { obj -> Infrastructure.isResultDeliveryIssue(obj) }
        val retryPending = fresh && issues.stream()
            .anyMatch { obj -> Infrastructure.automaticallyRetried(obj) }
        val color =
            if (!online) FactoryStyle.MUTED else if (storageBlocked || faulty) FactoryStyle.RED else if (retryPending) FactoryStyle.AMBER else if (fresh) FactoryStyle.GREEN else if (unreachable) FactoryStyle.MUTED else FactoryStyle.AMBER
        val status =
            if (!online) "Stand veraltet" else if (storageBlocked) "Arbeitsbereich nicht verfügbar" else if (faulty) "Fehlerhaft" else if (deliveryPending) RESULT_DELIVERY_PENDING else if (retryPending) "Automatischer Wiederholungsversuch folgt." else if (fresh) "Online" else if (unreachable) "Nicht erreichbar" else "Wartet auf Runner-Rückmeldung"
        val opencode = runner.optJSONObject("opencode")
        val runtimeVersion: String = IntentFlow.Companion.field(opencode, "version")
        val runtime = when (IntentFlow.Companion.field(opencode, "status")) {
            "ready" -> "bereit"
            "unavailable" -> "nicht erreichbar"
            "unsupported" -> "Version nicht unterstützt"
            "not_configured" -> "nicht eingerichtet"
            else -> "Status unbekannt"
        }
        val location = when (IntentFlow.Companion.field(runner, "location")) {
            "server" -> "Auf dem Factory-Server"
            "local" -> "Externer Runner"
            else -> ""
        }
        val releasing = runner.optBoolean("release_running")
        val syncing = syncing(runner)
        val work: MutableList<String> = ArrayList<String>()
        if (releasing) work.add("Release läuft")
        if (activity != null && activity.hasCommands()) work.add(activity.text())
        var headerActivity = java.lang.String.join(" · ", work)
        if (!headerActivity.isEmpty() && !fresh) headerActivity += " (letzter Stand)"
        val infrastructureWork: MutableList<String> = ArrayList<String>(work)
        if (syncing) infrastructureWork.add("Sync läuft")
        if (infrastructureWork.isEmpty()) infrastructureWork.add("Leerlauf")
        val workText = java.lang.String.join(
            " · ",
            infrastructureWork
        ) + (if (fresh) "" else " (letzter Stand)")
        return Node(
            Kind.RUNNER,
            runner.optString("name", "Runner"),
            RunnerRole.icon(runner),
            status,
            color,
            if (fresh && !faulty && !storageBlocked && !deliveryPending && "unsupported" == IntentFlow.Companion.field(
                    opencode,
                    "status"
                )
            ) FactoryStyle.AMBER else color,
            resourceFacts(
                java.util.List.of<String>(
                    address(runner, fresh),
                    location,
                    RunnerRole.label(runner),
                    version(IntentFlow.Companion.field(runner, "version"), -1),
                    if (storageBlocked) workspaceError else "OpenCode: " + (if (fresh) runtime else "Stand veraltet") + (if (runtimeVersion.isEmpty()) "" else " · " + runtimeVersion),
                    workText
                ), runner.optJSONObject("resources"), fresh
            ),
            observed,
            fresh && (releasing || syncing || activity != null && activity.active > 0),
            IntentFlow.Companion.field(runner, "id"),
            headerActivity
        )
    }

    @JvmStatic
    fun resourceFacts(
        facts: List<String>,
        usage: JSONObject?,
        online: Boolean
    ): List<String> = projectResourceFacts(facts, usage, online)

    internal fun cpuText(usage: JSONObject, field: String?): String = projectCpuText(usage, field)

    internal fun memoryValue(usage: JSONObject, field: String?): String =
        projectMemoryValue(usage, field)

    internal fun memoryText(bytes: Long): String = projectMemoryText(bytes)

    internal fun age(now: Long, observed: Long): Long {
        return if (observed <= 0) Long.MAX_VALUE else max(0, now - observed) / 1000
    }

    internal fun address(node: JSONObject?, fresh: Boolean): String {
        val ip: String = IntentFlow.Companion.field(node, "ip")
        val ping = if (!fresh || node == null) -1 else node.optLong("ping_ms", -1)
        return (if (TextPolicy.blank(ip)) "IP unbekannt" else ip) + " · " + (if (ping < 0) "Ping unbekannt" else "Ping " + ping + " ms")
    }

    internal fun version(version: String, protocol: Int): String {
        return ((if (TextPolicy.blank(version)) "Version unbekannt" else if (version.startsWith("v")) version else "v" + version)
                + (if (protocol < 0) "" else " · Protokoll " + protocol))
    }

    internal fun compatibility(server: Int, client: Int, fresh: Boolean): String {
        return if (!fresh || server < 0 || client < 0) "" else if (server == client) "Protokoll kompatibel" else "Protokoll inkompatibel"
    }

    internal data class RunnerWork(
        val lines: List<String>,
        val readFailures: List<String>,
        val deliveryFailures: List<String>
    ) {
        fun lines() = lines
        fun readFailures() = readFailures
        fun deliveryFailures() = deliveryFailures

        constructor(lines: List<String>) : this(
            lines,
            mutableListOf<String>(),
            mutableListOf<String>()
        )
    }

    internal enum class Kind {
        SERVER, THIS_DEVICE, CLIENT, RUNNER
    }

    internal data class Node(
        val kind: Kind,
        val title: String,
        val icon: Int,
        val status: String,
        val color: Int,
        val linkColor: Int,
        val facts: List<String>,
        val observed: Long,
        val working: Boolean,
        val runnerId: String,
        val activity: String
    ) {
        fun kind() = kind
        fun title() = title
        fun icon() = icon
        fun status() = status
        fun color() = color
        fun linkColor() = linkColor
        fun facts() = facts
        fun observed() = observed
        fun working() = working
        fun runnerId() = runnerId
        fun activity() = activity

        @JvmOverloads
        constructor(
            kind: Kind, title: String, icon: Int, status: String, color: Int, linkColor: Int,
            facts: List<String>, observed: Long, working: Boolean, runnerId: String = ""
        ) : this(
            kind,
            title,
            icon,
            status,
            color,
            linkColor,
            facts,
            observed,
            working,
            runnerId,
            ""
        )

        fun sameDisplay(other: Node): Boolean {
            return kind == other.kind && title == other.title && icon == other.icon && status == other.status
                    && color == other.color && linkColor == other.linkColor && facts == other.facts && working == other.working && runnerId == other.runnerId && activity == other.activity
        }
    }

    /** Keep topology observations out of the snapshot used by navigation and OpenCode.  */
    internal class Observations {
        internal var endpoint = ""
        internal var navigationSnapshot: JSONObject? = null
        internal var latest: JSONObject? = null
        internal var clients: List<JSONObject>? = mutableListOf<JSONObject>()

        fun clear() {
            endpoint = ""
            navigationSnapshot = null
            latest = null
            clients = mutableListOf<JSONObject>()
        }

        fun open(endpoint: String, snapshot: JSONObject?) {
            if (this.endpoint != endpoint) clear()
            this.endpoint = endpoint
            if (navigationSnapshot !== snapshot) {
                navigationSnapshot = snapshot
                latest = snapshot
            }
        }

        fun update(endpoint: String?, snapshot: JSONObject?, clients: List<JSONObject>?) {
            if (this.endpoint != endpoint) return
            if (snapshot != null) latest = snapshot
            if (clients != null) this.clients = clients
        }

        fun nodes(
            status: String,
            color: Int,
            online: Boolean,
            internet: Boolean,
            now: Long
        ): MutableList<Node> {
            return Infrastructure.nodes(
                latest,
                clients!!,
                endpoint,
                status,
                color,
                online,
                internet,
                now
            )
        }

        fun runnerWork(id: String, online: Boolean, now: Long): RunnerWork {
            return runnerWork(latest, id, online, now)
        }

        fun runnerNode(id: String, online: Boolean, now: Long): Node? {
            return if (latest == null) null else IntentFlow.Companion.records(
                latest!!.optJSONArray(
                    "runners"
                )
            ).stream()
                .filter { r: JSONObject? -> id == IntentFlow.Companion.field(r, "id") }.findFirst()
                .map<Node>(Function { r: JSONObject? -> Infrastructure.runner(r!!, online, now) })
                .orElse(null)
        }
    }

    internal class Activity {
        @JvmField
        var active = 0
        @JvmField
        var waiting = 0
        @JvmField
        var queued = 0
        fun hasCommands(): Boolean {
            return active > 0 || waiting > 0 || queued > 0
        }

        fun add(state: String?, waits: Boolean) {
            if ("pending" == state) queued++ else if (waits) waiting++ else active++
        }

        fun text(): String {
            val parts: MutableList<String> = ArrayList<String>()
            if (active > 0) parts.add(active.toString() + " aktiv")
            if (waiting > 0) parts.add(waiting.toString() + (if (waiting == 1) " wartet auf Antwort" else " warten auf Antwort"))
            if (queued > 0) parts.add(queued.toString() + " eingereiht")
            return if (parts.isEmpty()) "Leerlauf" else java.lang.String.join(" · ", parts)
        }
    }
}
