package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.RED
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class InfrastructureTest {
    @Test
    fun runnerStartupIsDistinctFromOfflineAndDisplaysTheFailure() {
        val runner = JSONObject().put("id", "r").put("connection", "unreachable")
        fun node() = Infrastructure.runner(runner, true)
        assertEquals(MUTED, node().color)
        runner.put("starting", true)
        assertTrue(node().card!!.starting)
        assertEquals(FactoryStyle.BLUE, node().color)
        runner.put("starting", false).put("startup_error", "Verbindung abgebrochen")
        assertFalse(node().card!!.starting)
        assertEquals(RED, node().color)
        assertTrue(node().status.contains("Verbindung abgebrochen"))
        runner.remove("startup_error")
        runner.put("connection", "online")
        assertEquals(GREEN, node().color)
    }

    @Test
    fun topologyCacheRetainsObservationsOfflineAndRejectsOtherEndpoints() {
        val observations = Infrastructure.Observations()
        val first = "https://first.example"
        val second = "https://second.example"
        val initial = JSONObject().put("server_version", "1.2.3")
        val polled = JSONObject("""{"server_version":"1.2.4","runners":[]}""")
        val desktop =
            JSONObject()
                .put("id", "desktop:fixture")
                .put("name", "Fixture Desktop")
                .put("observed_unix_ms", 100000)
        observations.open(first, initial)
        observations.update(first, polled, mutableListOf<JSONObject>(desktop))
        observations.open(first, initial) // Reopen after an unsuccessful refresh.
        val offline = observations.nodes("Offline", MUTED, false, false, 100000)
        assertTrue(offline.get(0).facts.contains("v1.2.4"))
        assertEquals(2, offline.size)
        assertEquals(
            "Fixture Desktop",
            observations.nodes("Online", GREEN, true, false, 100001).last().title,
        )

        observations.open(first, JSONObject().put("server_version", "1.2.5"))
        assertTrue(
            observations.nodes("Online", GREEN, true, false, 100000).get(0).facts.contains("v1.2.5")
        )
        observations.open(second, JSONObject().put("server_version", "2.0.0"))
        observations.update(first, polled, mutableListOf<JSONObject>(desktop))
        val switched = observations.nodes("Online", GREEN, true, false, 100000)
        assertTrue(switched.get(0).facts.contains("v2.0.0"))
        assertEquals(2, switched.size.toLong())
    }

    @Test
    fun cardsUseReportedDetailsAndRetainOfflineObservations() {
        val snapshot =
            JSONObject(
                """
                {"server_version":"1.2.3","protocol_version":${Api.PROTOCOL_VERSION},
                 "runners":[{"id":"r","name":"Build Runner","connection":"online","location":"server",
                             "ip":"192.0.2.4","ping_ms":13,"version":"1.2.1","last_seen_unix_ms":100000,
                             "opencode":{"status":"ready","version":"1.0.0"}}],
                 "commands":[{"id":"a","runner_id":"r","state":"accepted"},
                             {"id":"b","runner_id":"r","state":"accepted"},
                             {"id":"c","runner_id":"r","state":"pending"},
                             {"id":"checkpoint","kind":"checkpoint","runner_id":"r","state":"accepted"},
                             {"id":"check","kind":"check_open_code","runner_id":"r","state":"accepted"}],
                 "manual_sessions":["a","b","c","check"],
                 "questions":[{"command_id":"b","state":"pending"}]}
                
                """
                    .trimIndent()
            )
        val own =
            JSONObject()
                .put("id", "device:" + Api.CLIENT_ID)
                .put("ip", "198.51.100.3")
                .put("observed_unix_ms", 100000)
                .put("ping_ms", 27)
        val desktop =
            JSONObject(
                """
                {"name":"Desktop","id":"desktop:other","version":"1.1.0","ip":"192.0.2.5",
                  "protocol_version":${Api.PROTOCOL_VERSION+1},"observed_unix_ms":100000,"operating_system":"Windows"}
                
                """
                    .trimIndent()
            )
        val clients = mutableListOf<JSONObject>(own, desktop)
        val url = "https://factory.example"
        val nodes =
            Infrastructure.nodes(snapshot, clients, url, "Online", GREEN, true, true, 100100)
        assertEquals("Factory-Server", nodes.get(0).title)
        assertEquals(
            mutableListOf<String>(
                url,
                "v1.2.3 · Protokoll ${Api.PROTOCOL_VERSION}",
                "Protokoll kompatibel",
                "2 aktiv · 1 wartet auf Antwort · 1 eingereiht",
            ),
            nodes.get(0).facts,
        )
        assertEquals(4, nodes.size.toLong()) // The current device is enriched, not added twice.
        assertTrue(nodes.get(1).facts.contains("198.51.100.3 · Ping 27 ms"))
        assertTrue(nodes.get(1).facts.contains("Über Internet verbunden"))
        assertTrue(nodes.get(2).facts.contains("Protokoll inkompatibel"))
        assertEquals("Desktop (Windows)", nodes.get(2).title)
        assertEquals(R.drawable.ic_desktop.toLong(), nodes.get(2).icon.toLong())
        assertEquals(RED.toLong(), nodes.get(2).linkColor.toLong())
        assertEquals(
            mutableListOf<String>(
                "192.0.2.4 · Ping 13 ms",
                "v1.2.1 · OpenCode 1.0.0",
                "Chats & Intents",
                "Sync-Status unbekannt",
            ),
            nodes.get(3).facts,
        )
        assertEquals("2 aktiv · 1 wartet auf Antwort · 1 eingereiht", nodes[3].activity)
        assertTrue(nodes.get(3).working)

        val stale =
            Infrastructure.nodes(snapshot, clients, url, "Online", GREEN, true, false, 131000)
        assertEquals(3, stale.size)
        assertEquals("Dieses Gerät", stale[1].status)
        // Client presence expires locally; only the Factory evaluates runner heartbeats.
        assertEquals("Online", stale[2].status)
        assertTrue(stale[2].working)
        val offline =
            Infrastructure.nodes(snapshot, clients, url, "Offline", MUTED, false, false, 100100)
        assertEquals("Offline", offline.get(0).status)
        assertEquals(3, offline.size)
        assertEquals("Offline", offline[2].status)
        assertEquals(
            "2 aktiv · 1 wartet auf Antwort · 1 eingereiht (letzter Stand)",
            offline[2].activity,
        )
        assertTrue(offline[2].facts.contains("192.0.2.4 · Ping unbekannt"))
        assertTrue(
            offline.stream().allMatch { node: Infrastructure.Node? ->
                requireNotNull(node).linkColor == MUTED
            }
        )
        assertFalse(offline[2].working)

        snapshot.getJSONArray("commands").getJSONObject(0).put("state", "succeeded")
        snapshot.getJSONArray("commands").getJSONObject(3).put("state", "succeeded")
        val waiting =
            Infrastructure.nodes(snapshot, clients, url, "Online", GREEN, true, true, 100100)
        assertFalse(waiting.get(3).working) // An open question and a queued command are not work.
    }

    @Test
    fun livePresenceReplacesOnlyRunners() {
        val snapshot =
            JSONObject("{\"commands\":[{\"id\":\"work\"}],\"runners\":[{\"id\":\"old\"}]}")
        val presence = JSONObject("{\"runners\":[{\"id\":\"live\"}],\"clients\":[]}")
        val merged = Infrastructure.withPresence(snapshot, presence)
        assertEquals("old", snapshot.getJSONArray("runners").getJSONObject(0).getString("id"))
        assertEquals("live", merged.getJSONArray("runners").getJSONObject(0).getString("id"))
        assertSame(snapshot.getJSONArray("commands"), merged.getJSONArray("commands"))
    }

    @Test
    fun activeReleaseMarksOnlyTheAssignedOnlineRunner() {
        val runner =
            JSONObject(
                "{\"id\":\"release\",\"connection\":\"online\",\"last_seen_unix_ms\":100000,\"release_running\":true}"
            )
        val idle =
            JSONObject("{\"id\":\"idle\",\"connection\":\"online\",\"last_seen_unix_ms\":100000}")
        assertTrue(Infrastructure.runner(runner, true).working)
        assertEquals("Release läuft", Infrastructure.runner(runner, true).activity)
        assertFalse(Infrastructure.runner(idle, true).working)
        assertFalse(Infrastructure.runner(runner, false).working)
        runner.remove("release_running")
        assertFalse(Infrastructure.runner(runner, true).working)
    }
}
