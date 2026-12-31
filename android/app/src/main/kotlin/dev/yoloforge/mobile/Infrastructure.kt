package dev.yoloforge.mobile

import kotlin.math.max
import org.json.JSONArray
import org.json.JSONObject

/** Information from the same snapshot and client observations as the desktop topology. */
internal object Infrastructure {
    fun withPresence(snapshot: JSONObject, presence: JSONObject): JSONObject {
        val merged = JSONObject()
        val keys = snapshot.keys()
        while (keys.hasNext()) {
            val key = keys.next()
            if (
                ("runner_activity" != key) &&
                    ("runner_work" != key) &&
                    ("server_resources" != key) &&
                    ("connected_desktops" != key)
            )
                merged.put(key, snapshot.get(key))
        }
        val activity = presence.optJSONObject("runner_activity")
        if (activity != null) merged.put("runner_activity", activity)
        val work = presence.optJSONObject("runner_work")
        if (work != null) merged.put("runner_work", work)
        val resources = presence.optJSONObject("server_resources")
        if (resources != null) merged.put("server_resources", resources)
        presence.optJSONArray("connected_desktops")?.let { merged.put("connected_desktops", it) }
        return merged.put("runners", presence.getJSONArray("runners"))
    }

    fun observePresence(
        snapshot: JSONObject?,
        presence: JSONObject?,
        runnerId: String?,
    ): JSONObject? {
        if (
            presence == null &&
                (runnerId == null || snapshot == null || snapshot.optJSONArray("runners") == null)
        )
            return null
        val merged =
            Infrastructure.withPresence(
                snapshot ?: JSONObject(),
                requireNotNull(presence ?: snapshot),
            )
        return merged
    }

    data class RunnerDetails(val availability: RunnerAvailability?, val work: RunnerWork)

    fun runnerDetails(snapshot: JSONObject?, id: String, online: Boolean): RunnerDetails {
        val runner =
            IntentFlow.records(snapshot?.optJSONArray("runners")).firstOrNull {
                id == IntentFlow.field(it, "id")
            }
        val availability = runner?.runnerAvailability(online)
        val work =
            when {
                !online -> RunnerWork("Keine Verbindung zur Factory.")
                runner == null -> RunnerWork("Der Runner ist noch nicht verbunden.")
                availability?.fresh != true -> RunnerWork("Runner nicht erreichbar")
                else -> runnerWork(runner, snapshot?.optJSONObject("runner_work")?.optJSONArray(id))
            }
        return RunnerDetails(availability, work)
    }

    private fun runnerWork(runner: JSONObject, rows: JSONArray?): RunnerWork {
        val tasks = buildList {
            if (runner.optBoolean("release_running")) add("Release läuft")
            if (syncing(runner)) add("Sync läuft")
            for (row in IntentFlow.records(rows)) {
                add(
                    runnerWorkLabel(
                        IntentFlow.field(row, "kind"),
                        IntentFlow.field(row, "role"),
                        IntentFlow.field(row, "project"),
                        IntentFlow.field(row, "intent_key"),
                        IntentFlow.field(row, "title"),
                    )
                )
            }
        }
        return RunnerWork.project(runnerIssues(runner), tasks)
    }

    private fun runnerActivity(snapshot: JSONObject): Map<String, RunnerActivity> {
        val observed = snapshot.optJSONObject("runner_activity")
        if (observed != null)
            return buildMap {
                for (id in observed.keys()) {
                    val counts = observed.optJSONObject(id) ?: continue
                    put(
                        id,
                        RunnerActivity(
                            counts.optInt("running"),
                            counts.optInt("waiting"),
                            counts.optInt("queued"),
                        ),
                    )
                }
            }

        val flow = IntentFlow(snapshot)
        val commands = flow.list("commands")
        if (commands.isEmpty()) return emptyMap()
        val closed =
            flow.list("session_closures").mapTo(hashSetOf()) {
                IntentFlow.field(it, "root_command_id")
            }
        val stopped =
            flow.list("runtime_terminations").mapTo(hashSetOf()) {
                IntentFlow.field(it, "command_id")
            }
        val held =
            flow
                .list("controls")
                .asSequence()
                .filter { IntentFlow.field(it, "state") != "released" }
                .mapTo(hashSetOf()) { IntentFlow.field(it, "stream_id") }
        val questions =
            flow
                .list("questions")
                .asSequence()
                .filter { OpenCodeQuestion.isOpen(it) }
                .mapTo(hashSetOf()) { IntentFlow.field(it, "command_id") }
        // A terminal continuation supersedes its predecessor even when it contributes no activity.
        val latest = mutableMapOf<String, Long>()
        for (command in commands) {
            if (IntentFlow.field(command, "kind") == "run_agent") {
                latest.merge(IntentFlow.root(command), command.optLong("created_unix_ms"), ::maxOf)
            }
        }
        val result = mutableMapOf<String, RunnerActivity>()
        for (command in commands) {
            val state = IntentFlow.field(command, "state")
            if (state != "pending" && state != "accepted") continue
            val kind = IntentFlow.field(command, "kind")
            val id = IntentFlow.field(command, "id")
            val root = IntentFlow.root(command)
            val streamId = IntentFlow.field(command, "stream_id")
            if (kind == "check_open_code" || root in closed || id in stopped || streamId in held)
                continue
            if (kind == "run_agent" && command.optLong("created_unix_ms") < latest.getValue(root))
                continue
            val runner = IntentFlow.field(command, "runner_id")
            val stream = flow.find("streams", streamId)
            if (stream != null) {
                if (stream.has("runner_id") && IntentFlow.field(stream, "runner_id") != runner)
                    continue
                if (stream.optLong("ownership_epoch") != command.optLong("ownership_epoch"))
                    continue
            }
            result
                .getOrPut(runner) { RunnerActivity() }
                .record(state, IntentFlow.phase(command), id in questions)
        }
        return result
    }

    fun nodes(
        snapshot: JSONObject?,
        clients: List<JSONObject>,
        base: String,
        connection: String?,
        connectionColor: Int,
        online: Boolean,
        internet: Boolean,
        now: Long,
    ): MutableList<Node> {
        var snapshot = snapshot
        if (snapshot == null) snapshot = JSONObject()
        val protocol = snapshot.optInt("protocol_version", -1)
        val perRunner = runnerActivity(snapshot)
        val total = RunnerActivity()
        for (activity in perRunner.values) {
            total.active += activity.active
            total.waiting += activity.waiting
            total.queued += activity.queued
        }
        val totalText = total.text()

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
                        version(IntentFlow.field(snapshot, "server_version"), protocol),
                        compatibility(protocol, Api.PROTOCOL_VERSION, online),
                        totalText,
                    ),
                    snapshot.optJSONObject("server_resources"),
                    online,
                ),
                0,
                false,
                "",
                if (online && total.hasCommands()) totalText else "",
            )
        )
        val active = clients.filter { online && age(now, it.optLong("observed_unix_ms")) < 30 }
        val (own, peers) = active.partition { it.optString("id").endsWith(":${Api.CLIENT_ID}") }
        result.add(client(own.firstOrNull(), true, protocol, online, internet))
        peers
            .sortedWith(
                compareBy<JSONObject> { IntentFlow.field(it, "name") }
                    .thenBy { IntentFlow.field(it, "id") }
            )
            .forEach { client: JSONObject? ->
                result.add(client(client, false, protocol, online, false))
            }
        val runners: MutableList<JSONObject> = IntentFlow.records(snapshot.optJSONArray("runners"))
        // Mirror the desktop's server-hosted runner priority without disturbing order within a
        // group.
        runners.sortBy { IntentFlow.field(it, "location") != "server" }
        for (runner in runners) result.add(
            runner(runner, online, perRunner[IntentFlow.field(runner, "id")])
        )
        return result
    }

    private fun client(
        client: JSONObject?,
        self: Boolean,
        serverProtocol: Int,
        online: Boolean,
        internet: Boolean,
    ): Node {
        val observed = if (client == null) 0 else client.optLong("observed_unix_ms")
        val protocol = if (self) Api.PROTOCOL_VERSION else client!!.optInt("protocol_version", -1)
        val name = if (self) "YoloForge Android" else client!!.optString("name", "Client")
        val os: String = IntentFlow.field(client, "operating_system")
        val title = if ("Desktop" == name && !TextPolicy.blank(os)) name + " (" + os + ")" else name
        val color = if (online) FactoryStyle.GREEN else FactoryStyle.BLUE
        val link =
            if (!online) FactoryStyle.MUTED
            else
                (if (serverProtocol >= 0 && protocol >= 0 && serverProtocol != protocol)
                    FactoryStyle.RED
                else color)
        return Node(
            if (self) Kind.THIS_DEVICE else Kind.CLIENT,
            title,
            if (internet) R.drawable.ic_globe
            else if ("Desktop" == name) R.drawable.ic_desktop
            else if (self || "Android" == name) R.drawable.ic_device_mobile
            else R.drawable.ic_terminal_window,
            if (self) "Dieses Gerät" else "Kürzlich aktiv",
            color,
            link,
            java.util.List.of<String>(
                address(client, online),
                version(
                    if (self) BuildConfig.VERSION_NAME else IntentFlow.field(client, "version"),
                    protocol,
                ),
                compatibility(serverProtocol, protocol, online),
                if (internet) "Über Internet verbunden" else "",
            ),
            observed,
            false,
        )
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

    fun resourceFacts(facts: List<String>, usage: JSONObject?, online: Boolean): List<String> =
        projectResourceFacts(facts, usage, online)

    internal fun cpuText(usage: JSONObject, field: String?): String = projectCpuText(usage, field)

    internal fun memoryValue(usage: JSONObject, field: String?): String =
        projectMemoryValue(usage, field)

    internal fun memoryText(bytes: Long): String = projectMemoryText(bytes)

    internal fun age(now: Long, observed: Long): Long {
        return if (observed <= 0) Long.MAX_VALUE else max(0, now - observed) / 1000
    }

    internal fun address(node: JSONObject?, fresh: Boolean): String {
        val ip: String = IntentFlow.field(node, "ip")
        val ping = if (!fresh || node == null) -1 else node.optLong("ping_ms", -1)
        return (if (TextPolicy.blank(ip)) "IP unbekannt" else ip) +
            " · " +
            (if (ping < 0) "Ping unbekannt" else "Ping " + ping + " ms")
    }

    internal fun version(version: String, protocol: Int): String =
        infrastructureVersion(version, protocol)

    internal fun compatibility(server: Int, client: Int, fresh: Boolean): String {
        return if (!fresh || server < 0 || client < 0) ""
        else if (server == client) "Protokoll kompatibel" else "Protokoll inkompatibel"
    }

    internal enum class Kind {
        SERVER,
        THIS_DEVICE,
        CLIENT,
        RUNNER,
    }

    internal data class Node(
        val kind: Kind,
        override val title: String,
        val icon: Int,
        override val status: String,
        override val color: Int,
        override val linkColor: Int,
        private val details: List<String>,
        val observed: Long,
        val working: Boolean,
        val runnerId: String,
        val activity: String,
        override val card: RunnerCard? = null,
    ) : InfrastructureCardContent {

        override val section: InfrastructureSection
            get() =
                when (kind) {
                    Kind.SERVER -> InfrastructureSection.FACTORY
                    Kind.THIS_DEVICE,
                    Kind.CLIENT -> InfrastructureSection.CLIENTS
                    Kind.RUNNER -> InfrastructureSection.RUNNERS
                }

        override val facts: List<String>
            get() = card?.facts() ?: details

        constructor(
            kind: Kind,
            title: String,
            icon: Int,
            status: String,
            color: Int,
            linkColor: Int,
            facts: List<String>,
            observed: Long,
            working: Boolean,
            runnerId: String = "",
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
            "",
        )

        fun sameDisplay(other: Node): Boolean {
            return kind == other.kind &&
                title == other.title &&
                icon == other.icon &&
                status == other.status &&
                color == other.color &&
                linkColor == other.linkColor &&
                details == other.details &&
                working == other.working &&
                runnerId == other.runnerId &&
                activity == other.activity &&
                card == other.card
        }
    }

    /** Keep topology observations out of the snapshot used by navigation and OpenCode. */
    internal class Observations {
        internal var endpoint = ""
        internal var navigationSnapshot: JSONObject? = null
        internal var latest: JSONObject? = null
        private var presence: JSONObject? = null
        val connections = RunnerConnections()
        internal var clients: List<JSONObject>? = mutableListOf<JSONObject>()

        fun clear() {
            endpoint = ""
            navigationSnapshot = null
            latest = null
            presence = null
            connections.update(null)
            clients = mutableListOf<JSONObject>()
        }

        fun open(endpoint: String, snapshot: JSONObject?) {
            if (this.endpoint != endpoint) clear()
            this.endpoint = endpoint
            if (navigationSnapshot !== snapshot) {
                navigationSnapshot = snapshot
                latest = presence?.let { withPresence(snapshot ?: JSONObject(), it) } ?: snapshot
            }
        }

        fun update(endpoint: String?, snapshot: JSONObject?, clients: List<JSONObject>?) {
            if (this.endpoint.isEmpty() && !endpoint.isNullOrEmpty()) this.endpoint = endpoint
            if (this.endpoint != endpoint) return
            if (snapshot != null) {
                presence = snapshot
                connections.update(snapshot)
                latest = snapshot
            }
            if (clients != null) this.clients = clients
        }

        fun nodes(
            status: String,
            color: Int,
            online: Boolean,
            internet: Boolean,
            now: Long,
        ): MutableList<Node> {
            return Infrastructure.nodes(
                latest,
                clients!!,
                endpoint,
                status,
                color,
                online,
                internet,
                now,
            )
        }

        fun runnerDetails(id: String, online: Boolean) =
            Infrastructure.runnerDetails(latest, id, online)
    }
}
