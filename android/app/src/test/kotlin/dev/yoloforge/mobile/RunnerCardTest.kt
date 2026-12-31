package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RunnerCardTest {
    private fun runner(): JSONObject =
        JSONObject()
            .put("id", "r")
            .put("name", "Runner")
            .put("connection", "online")
            .put("last_seen_unix_ms", 100000)
            .put("version", "0.2.158")
            .put("ip", "192.0.2.1")
            .put("ping_ms", 12)
            .put("opencode", JSONObject().put("status", "ready").put("version", "2.4.1"))
            .put(
                "project_sync",
                JSONObject()
                    .put("projects", 1)
                    .put("behind", 0)
                    .put("blocked", 0)
                    .put("syncing", false),
            )
            .put(
                "project_sync_status",
                JSONObject().put("p", JSONObject().put("applied", "head").put("confirmed", true)),
            )
            .put(
                "resources",
                JSONObject()
                    .put("process_memory_bytes", 104857600)
                    .put("process_cpu_percent", 1)
                    .put("host_cpu_percent", 10)
                    .put("host_memory_used_bytes", 1073741824)
                    .put("host_memory_total_bytes", 8589934592),
            )

    @Test
    fun problemsRemainSeparateFromAvailabilityAndBothSyncIndicators() {
        val runner =
            runner()
                .put(
                    "issues",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("operation", "Historical statistics source")
                                .put("message", "Snapshot cannot be read")
                                .put("retrying", false)
                        )
                        .put(
                            JSONObject()
                                .put("operation", "Intent worktree cleanup")
                                .put("message", "Factory request failed")
                                .put("retrying", true)
                        ),
                )
        val snapshot =
            JSONObject()
                .put("runners", JSONArray().put(runner))
                .put("project_sync", JSONObject().put("p", JSONObject().put("head", "head")))
                .put("runner_activity", JSONObject().put("r", JSONObject().put("running", 1)))
        for (now in listOf(100000L, 160000L, 500000L)) {
            val node = Infrastructure.runner(runner, true)
            assertEquals("Online", node.status)
            assertEquals(FactoryStyle.GREEN, node.color)
            val card = requireNotNull(node.card)
            assertEquals("192.0.2.1 · Ping 12 ms", card.address)
            assertEquals("v0.2.158 · OpenCode 2.4.1", card.versions)
            assertEquals("Chats & Intents", card.type)
            assertEquals("Sync aktuell", card.sync)
            assertEquals(FactoryStyle.GREEN, card.syncColor)
            assertEquals(2, card.problems.size)
            assertEquals("2 Probleme", card.problemSummary)
            assertEquals(FactoryStyle.RED, card.problemColor)
            assertEquals(FactoryStyle.RED, card.problems[0].color)
            assertEquals(FactoryStyle.AMBER, card.problems[1].color)
            assertTrue(card.problems[0].message.contains("Snapshot cannot be read"))
            assertEquals(
                listOf(card.address, card.versions, card.type, card.sync),
                card.facts().take(4),
            )
            assertEquals(2, card.resources.size)
            assertTrue(
                card.resources[0].startsWith("CPU ") && card.resources[0].contains(" · RAM ")
            )
            assertFalse(card.resources[0].contains("Host"))
            assertTrue(
                card.resources[1].startsWith("Host: CPU ") && card.resources[1].contains(" · RAM ")
            )
            assertEquals(card.resources, card.facts().takeLast(card.resources.size))
            val header =
                ConnectionHeader.items(
                        snapshot,
                        snapshot,
                        ProjectSync(snapshot, "p", true),
                        "p",
                        true,
                        "Online",
                        FactoryStyle.GREEN,
                        now,
                    )[1]
            assertEquals(FactoryStyle.GREEN, header.color)
            assertEquals(SyncStatus.CURRENT, header.sync)
            assertEquals("Online", requireNotNull(header.info.component).status)
        }
        val before = Infrastructure.runner(runner, true)
        runner.put("issues", JSONArray())
        val after = Infrastructure.runner(runner, true)
        assertEquals(before.color, after.color)
        assertEquals(before.card!!.sync, after.card!!.sync)
        assertTrue(after.card.problems.isEmpty())
        assertEquals("Probleme: keine", after.card.problemSummary)
        assertFalse("Diagnostic recovery must redraw its own section", before.sameDisplay(after))
    }

    @Test
    fun missingRunnerSummaryDoesNotTurnPerProjectActivityIntoAnAggregateSyncStatus() {
        val runner = runner()
        runner.remove("project_sync")
        runner.getJSONObject("project_sync_status").getJSONObject("p").put("syncing", true)
        val node = Infrastructure.runner(runner, true)
        assertTrue("Per-project activity is still reported as work", node.working)
        assertEquals("Sync-Status unbekannt", node.card!!.sync)
        assertEquals(FactoryStyle.MUTED, node.card.syncColor)
    }

    @Test
    fun missingOpenCodeVersionDoesNotAddAPlaceholderToTheRunnerVersion() {
        val runner = runner().put("opencode", JSONObject().put("status", "unavailable"))
        val card = requireNotNull(Infrastructure.runner(runner, true).card)
        assertEquals("v0.2.158", card.versions)
        assertEquals(listOf("OpenCode: nicht erreichbar"), card.problems.map { it.message })
    }

    @Test
    fun workspaceAndRuntimeDiagnosticsDoNotReplaceTransportAvailability() {
        val runner =
            runner()
                .put("opencode", JSONObject().put("status", "unsupported").put("version", "old"))
        runner.getJSONObject("resources").put("workspace_error", "No space left on device")
        for (connection in listOf("online", "unreachable", "suspect")) {
            runner.put("connection", connection)
            val node = Infrastructure.runner(runner, true)
            assertEquals(if (connection == "online") "Online" else "Offline", node.status)
            assertEquals(
                if (connection == "online") FactoryStyle.GREEN else FactoryStyle.MUTED,
                node.color,
            )
            assertTrue(
                requireNotNull(node.card).problems.any {
                    it.message.contains("No space left on device")
                }
            )
            assertTrue(
                requireNotNull(node.card).problems.any {
                    it.message.contains("Version nicht unterstützt")
                }
            )
        }
    }
}
