package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.label
import dev.yoloforge.mobile.IntentFlow.Companion.color
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.pillColor
import dev.yoloforge.mobile.IntentFlow.Companion.records
import java.util.Collections
import org.json.JSONObject

/** Snapshot/status projection; rendering never initiates a status request. */
internal object ConnectionHeader {
    data class Item(
        val key: String,
        val name: String,
        val detail: String,
        val icon: Int,
        val color: Int,
        val sync: ProjectSync.Status?,
        val info: InfoTooltip,
    ) {
        constructor(
            key: String,
            name: String,
            detail: String,
            icon: Int,
            color: Int,
            sync: ProjectSync.Status?,
            hint: String,
        ) : this(key, name, detail, icon, color, sync, InfoTooltip(name, hint))

        fun hint() = info.plainText()
    }

    fun items(
        snapshot: JSONObject?,
        presence: JSONObject?,
        sync: ProjectSync,
        project: String?,
        online: Boolean,
        connection: String,
        color: Int,
        now: Long,
    ): List<Item> {
        val items = ArrayList<Item>()
        val factorySync = if (project == null) null else sync.factoryStatus(online)
        val version = if (online) field(snapshot, "server_version") else connection
        val nodes =
            Infrastructure.nodes(presence, emptyList(), "", connection, color, online, false, now)
        val factoryInfo =
            InfoTooltip(
                "Factory",
                field(snapshot, "server_version"),
                emptyList(),
                InfoTooltip.Component(
                    connection,
                    if (online) GREEN else if (color == BLUE) BLUE else MUTED,
                    factorySync?.label ?: "",
                    resources(presence?.optJSONObject("server_resources"), online),
                    nodes[0].activity,
                    "",
                ),
            )
        items.add(
            Item(
                "factory",
                "Factory",
                version,
                R.drawable.ic_factory,
                color,
                factorySync,
                factoryInfo,
            )
        )
        val runners = records(presence?.optJSONArray("runners"))
        for (node in nodes) {
            if (node.kind != Infrastructure.Kind.RUNNER) continue
            val runner = runners.firstOrNull { node.runnerId == field(it, "id") }
            var status =
                sync.rows.firstOrNull { it.id == node.runnerId }?.status
                    ?: ProjectSync.Status.UNKNOWN
            if (!online || field(runner, "connection") != "online")
                status = ProjectSync.Status.OFFLINE
            val runnerVersion = field(runner, "version")
            val fresh = online && field(runner, "connection") == "online" && node.status == "Online"
            val pillStatus =
                if (!online || field(runner, "connection") in listOf("unreachable", "offline"))
                    "Offline"
                else node.status
            val pillColor = if (pillStatus == "Offline") MUTED else if (fresh) GREEN else node.color
            val info =
                InfoTooltip(
                        node.title,
                        runnerVersion,
                        emptyList(),
                        InfoTooltip.Component(
                            pillStatus,
                            pillColor,
                            if (project == null) "" else status.label,
                            resources(
                                runner?.optJSONObject("resources"),
                                online && field(runner, "connection") == "online",
                            ),
                            node.activity,
                            runnerNotes(runner),
                        ),
                    )
                    .section("Runner", RunnerRole.label(runner))
            items.add(
                Item(
                    "runner:" + node.runnerId,
                    node.title,
                    runnerVersion,
                    RunnerRole.icon(runner),
                    node.color,
                    if (project == null) null else status,
                    info,
                )
            )
        }
        return Collections.unmodifiableList(items)
    }

    private fun resources(usage: JSONObject?, online: Boolean): List<String> =
        if (usage == null) emptyList() else Infrastructure.resourceFacts(emptyList(), usage, online)

    private fun runnerNotes(runner: JSONObject?): String {
        if (runner == null) return ""
        val runtime =
            when (field(runner.optJSONObject("opencode"), "status")) {
                "unavailable" -> "OpenCode: nicht erreichbar"
                "unsupported" -> "OpenCode: Version nicht unterstützt"
                "not_configured" -> "OpenCode: nicht eingerichtet"
                else -> ""
            }
        return runtime
    }
}
