package dev.yoloforge.mobile

import java.net.SocketTimeoutException
import javax.net.ssl.SSLHandshakeException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DesktopParityTest {
    @Test
    fun infrastructureDropsExpiredPeersAtThirtySeconds() {
        val clients =
            listOf(
                JSONObject().put("name", "API-Client").put("observed_unix_ms", 100000),
                JSONObject().put("name", "Desktop").put("observed_unix_ms", 100001),
            )
        fun titles(online: Boolean) =
            Infrastructure.nodes(null, clients, "", "", 0, online, false, 130000).map { it.title }
        assertEquals(listOf("Factory-Server", "YoloForge Android", "Desktop"), titles(true))
        assertEquals(listOf("Factory-Server", "YoloForge Android"), titles(false))
    }

    @Test
    fun resourceMemoryShowsOnlyTotalIncludingChildrenInMib() {
        val usage =
            JSONObject()
                .put("process_memory_bytes", 358L * 1024 * 1024)
                .put("own_process_memory_bytes", 98L * 1024 * 1024)
        assertEquals(
            mutableListOf<String>("CPU — · RAM 358 MiB", "Host: CPU — · RAM — / —"),
            Infrastructure.resourceFacts(mutableListOf<String>(), usage, true),
        )
        usage.remove("own_process_memory_bytes")
        assertEquals(
            mutableListOf<String>("CPU — · RAM 358 MiB", "Host: CPU — · RAM — / —"),
            Infrastructure.resourceFacts(mutableListOf<String>(), usage, true),
        )
        usage.put("process_memory_bytes", 1536L * 1024 * 1024)
        assertEquals(
            mutableListOf<String>("CPU — · RAM 1536 MiB", "Host: CPU — · RAM — / —"),
            Infrastructure.resourceFacts(mutableListOf<String>(), usage, true),
        )
        assertEquals(
            mutableListOf<String>("RAM: Stand veraltet"),
            Infrastructure.resourceFacts(mutableListOf<String>(), usage, false),
        )
        assertTrue(Infrastructure.resourceFacts(mutableListOf<String>(), null, true).isEmpty())
    }

    @Test
    fun resourceMemoryUsesCurrentServerPresenceInsteadOfOldSnapshot() {
        val old =
            JSONObject().put("server_resources", JSONObject().put("process_memory_bytes", 999))
        val usage =
            JSONObject()
                .put("process_memory_bytes", 358L * 1024 * 1024)
                .put("own_process_memory_bytes", 98L * 1024 * 1024)
        val presence = JSONObject().put("runners", JSONArray()).put("server_resources", usage)
        val merged = Infrastructure.withPresence(old, presence)
        val server =
            Infrastructure.nodes(
                    merged,
                    mutableListOf<JSONObject>(),
                    "",
                    "Online",
                    0,
                    true,
                    false,
                    1000,
                )
                .get(0)
        assertTrue(server.facts.contains("CPU — · RAM 358 MiB"))
        assertEquals("Host: CPU — · RAM — / —", server.facts.last())
        assertEquals(999, old.getJSONObject("server_resources").getLong("process_memory_bytes"))
        presence.remove("server_resources")
        assertFalse(Infrastructure.withPresence(old, presence).has("server_resources"))
    }

    @Test
    fun runnerActivityUsesGlobalPresenceWithoutScopedCommands() {
        val presence =
            JSONObject()
                .put(
                    "runners",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", "working")
                                .put("connection", "online")
                                .put("last_seen_unix_ms", 1000)
                        )
                        .put(
                            JSONObject()
                                .put("id", "waiting")
                                .put("connection", "online")
                                .put("last_seen_unix_ms", 1000)
                        ),
                )
                .put(
                    "runner_activity",
                    JSONObject()
                        .put("working", JSONObject().put("running", 1))
                        .put("waiting", JSONObject().put("waiting", 1)),
                )
        val sync = JSONObject()
        val observed = Infrastructure.withPresence(sync, presence)
        val nodes =
            Infrastructure.nodes(
                observed,
                mutableListOf<JSONObject>(),
                "",
                "Online",
                0,
                true,
                false,
                1000,
            )
        assertTrue(nodes.get(2).working)
        assertFalse(nodes.get(3).working)
        assertEquals("1 wartet auf Antwort", nodes.get(3).activity)
        assertFalse(
            Infrastructure.nodes(
                    observed,
                    mutableListOf<JSONObject>(),
                    "",
                    "Offline",
                    0,
                    false,
                    false,
                    1000,
                )
                .get(2)
                .working
        )
        presence.put("runner_activity", JSONObject())
        assertFalse(
            Infrastructure.nodes(
                    Infrastructure.withPresence(sync, presence),
                    mutableListOf<JSONObject>(),
                    "",
                    "Online",
                    0,
                    true,
                    false,
                    1000,
                )
                .get(2)
                .working
        )
        assertFalse(sync.has("runner_activity"))
    }

    @Test
    fun onlyTransientSignInFailuresRetry() {
        assertTrue(Api.retrySignIn(SocketTimeoutException()))
        for (status in intArrayOf(408, 429, 500, 502, 503, 504)) assertTrue(
            Api.retrySignIn(Api.HttpFailure(status))
        )
        for (status in intArrayOf(400, 401, 403, 404, 409)) assertFalse(
            Api.retrySignIn(Api.HttpFailure(status))
        )
        assertFalse(Api.retrySignIn(SSLHandshakeException("invalid certificate")))
        assertFalse(Api.retrySignIn(IntentFlow.IncompatibleServer()))
    }

    @Test
    fun releaseIndicatorUsesRunningHistoryNotProjectBusyFlag() {
        val overview = JSONObject().put("busy", true)
        assertFalse(ProjectRelease.hasRunningRelease(null))
        assertFalse(ProjectRelease.hasRunningRelease(overview))
        assertTrue(ProjectRelease.busyReason(overview).contains("Projekt fortsetzen"))
        val release = JSONObject().put("status", "running").put("cancel_requested", true)
        overview.put(
            "history",
            JSONArray().put(JSONObject().put("status", "succeeded")).put(release),
        )
        assertTrue(ProjectRelease.hasRunningRelease(overview))
        assertTrue(ProjectRelease.busyReason(overview).contains("automatisch freigegeben"))
        release.put("status", "cancelled")
        assertFalse(ProjectRelease.hasRunningRelease(overview))
        assertTrue(ProjectRelease.busyReason(overview).contains("Projekt fortsetzen"))
    }
}
