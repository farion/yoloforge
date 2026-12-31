package dev.yoloforge.mobile

import org.json.JSONObject

internal fun gitTargetStand(report: JSONObject, commit: String, factoryHead: String): String {
    val path = IntentFlow.field(report, "path").ifEmpty { "diesen Checkout" }
    val local =
        when {
            commit.isNotEmpty() -> "Lokaler Commit $commit"
            report.optLong("seen_ms") > 0 || IntentFlow.field(report, "phase").isNotEmpty() ->
                "Kein lokaler Commit für $path gemeldet"
            else -> "Noch keine Git-Meldung für $path"
        }
    val factory =
        if (factoryHead.isEmpty()) "noch kein Factory-Commit gespeichert"
        else "Factory-Commit $factoryHead"
    return "$local · $factory"
}

internal fun gitTargetMessages(
    report: JSONObject,
    connected: Boolean,
    delays: List<SyncDelay>,
): List<String> {
    if (!connected) return offlineGitMessages(report)
    return buildList {
        val error = IntentFlow.field(report, "error")
        if (error.isNotEmpty() && delays.none { it.blocker.contains(error) }) add(error)
        if (delays.isEmpty()) {
            val request = IntentFlow.field(report, "request")
            if (request.isNotEmpty() && IntentFlow.field(report, "phase") != "syncing") {
                val path = IntentFlow.field(report, "path").ifEmpty { "diesen Checkout" }
                add("Übernahmeauftrag $request für $path eingereiht.")
            }
        }
        gitReportTime(report)?.let { add(it) }
    }
}
