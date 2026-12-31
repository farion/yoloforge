package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConnectionHeaderTest {
    @Test
    fun runnerTooltipOmitsTechnicalDiagnosticsButRunnerDetailsRetainThem() {
        val cleanup = "Intent-Bereinigung: C:\\workspaces\\sources\\build\\cargo.log"
        val runner =
            JSONObject()
                .put("id", "r")
                .put("name", "Runner")
                .put("version", "2.3")
                .put("connection", "online")
                .put("resources", JSONObject().put("workspace_error", cleanup))
                .put("opencode", JSONObject().put("status", "ready"))
                .put(
                    "issues",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("operation", "Factory model catalog notifications")
                                .put("message", "Factory nicht erreichbar")
                                .put("retrying", true)
                        )
                        .put(
                            JSONObject()
                                .put("operation", "Command 456")
                                .put("message", "Workspace storage full")
                                .put("retrying", false)
                        ),
                )
        val presence = JSONObject().put("runners", JSONArray().put(runner))
        for (online in booleanArrayOf(true, false)) {
            val info =
                ConnectionHeader.items(
                        presence,
                        presence,
                        ProjectSync(null, null, false),
                        null,
                        online,
                        "Online",
                        FactoryStyle.GREEN,
                        1000,
                    )
                    .get(1)
                    .info
            assertEquals("", requireNotNull(info.component).notes)
            for (diagnostic in
                listOf(
                    cleanup,
                    "Factory model catalog notifications",
                    "Factory nicht erreichbar",
                    "Workspace storage full",
                )) {
                assertFalse(info.plainText().contains(diagnostic))
            }
        }
        val problems = Infrastructure.runnerProblems(runner).map { it.message }
        assertTrue(problems.contains(cleanup))
        assertTrue(problems.any { it.contains("Workspace storage full") })
    }

    @Test
    fun runnerHealthIsGlobalWhileSyncBarsRemainProjectScoped() {
        val runner =
            JSONObject()
                .put("id", "r")
                .put("name", "Runner")
                .put("connection", "online")
                .put("last_seen_unix_ms", 1000)
                .put("opencode", JSONObject().put("status", "ready"))
                .put(
                    "project_sync_status",
                    JSONObject()
                        .put("current", JSONObject().put("applied", "head").put("confirmed", true))
                        .put("pending", JSONObject())
                        .put("blocked", JSONObject()),
                )
        val snapshot =
            JSONObject()
                .put("runners", JSONArray().put(runner))
                .put("runner_activity", JSONObject())
                .put(
                    "project_sync",
                    JSONObject()
                        .put("current", JSONObject().put("head", "head"))
                        .put(
                            "pending",
                            JSONObject().put("repairs", JSONObject().put("r", JSONObject())),
                        )
                        .put(
                            "blocked",
                            JSONObject()
                                .put("blocked", JSONObject().put("r", "Storage unavailable")),
                        ),
                )
        val projects = mutableListOf<String>("current", "pending", "blocked")
        val statuses =
            mutableListOf<ProjectSync.Status>(
                ProjectSync.Status.CURRENT,
                ProjectSync.Status.QUEUED,
                ProjectSync.Status.RETRYING,
            )
        for (online in booleanArrayOf(true, false)) {
            for (i in projects.indices) {
                val project = projects.get(i)
                val sync = ProjectSync(snapshot, project, online)
                val item =
                    ConnectionHeader.items(
                            snapshot,
                            snapshot,
                            sync,
                            project,
                            online,
                            "Online",
                            FactoryStyle.GREEN,
                            1000,
                        )
                        .get(1)
                assertEquals(
                    (if (online) FactoryStyle.GREEN else FactoryStyle.MUTED).toLong(),
                    item.color.toLong(),
                )
                assertEquals(
                    if (online) "Online" else "Offline",
                    requireNotNull(item.info.component).status,
                )
                assertEquals(if (online) statuses.get(i) else ProjectSync.Status.OFFLINE, item.sync)
            }
        }
    }

    @Test
    fun roleIconsAndInfrastructureTextFollowCapabilityNotLocationOrConnection() {
        for (location in mutableListOf<String>("server", "local")) {
            for (noIntents in booleanArrayOf(false, true)) {
                for (online in booleanArrayOf(false, true)) {
                    val runner =
                        JSONObject()
                            .put("id", "r")
                            .put("name", "Runner")
                            .put("version", "2.3")
                            .put("location", location)
                            .put("connection", "online")
                            .put("last_seen_unix_ms", 1000)
                            .put("opencode", JSONObject().put("status", "ready"))
                    if (noIntents) runner.put("capabilities", JSONArray().put("no-intents-v1"))
                    val presence = JSONObject().put("runners", JSONArray().put(runner))
                    val node = Infrastructure.runner(runner, online, 1000)
                    val item =
                        ConnectionHeader.items(
                                presence,
                                presence,
                                ProjectSync(null, null, false),
                                null,
                                online,
                                "Online",
                                FactoryStyle.GREEN,
                                1000,
                            )
                            .get(1)
                    val expected =
                        if (noIntents) R.drawable.ic_chat_circle_text else R.drawable.ic_cpu
                    val label = if (noIntents) "Nur Chats" else "Chats & Intents"
                    assertEquals(expected.toLong(), node.icon.toLong())
                    assertEquals(expected.toLong(), item.icon.toLong())
                    assertTrue(node.facts.contains(label))
                    assertTrue(item.hint().contains(label))
                    assertEquals("Runner", item.name)
                    assertEquals("2.3", item.detail) // Header adds no role text.
                    assertEquals(
                        (if (online) FactoryStyle.GREEN else FactoryStyle.MUTED).toLong(),
                        node.color.toLong(),
                    )
                }
            }
        }
        assertEquals(R.drawable.ic_cpu.toLong(), RunnerRole.icon(null).toLong())
        assertFalse(
            RunnerRole.noIntents(
                JSONObject().put("capabilities", JSONArray().put("future-feature"))
            )
        )
    }

    @Test
    fun unreachableRunnerIsGrayInInfrastructureAndHeaderDespiteCachedWorkAndErrors() {
        val runner =
            JSONObject()
                .put("id", "r")
                .put("name", "Runner")
                .put("connection", "unreachable")
                .put("last_seen_unix_ms", 1000)
                .put("release_running", true)
                .put("opencode", JSONObject().put("status", "unsupported"))
                .put("resources", JSONObject().put("workspace_error", "Workspace storage full"))
                .put(
                    "issues",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("operation", "Command 123")
                                .put("message", "Workspace storage full")
                                .put("retrying", false)
                        ),
                )
        val presence =
            JSONObject()
                .put("runners", JSONArray().put(runner))
                .put("runner_activity", JSONObject().put("r", JSONObject().put("running", 1)))
        val sync = ProjectSync(null, null, false)
        for (now in longArrayOf(1000, 62000)) {
            val nodes =
                Infrastructure.nodes(
                    presence,
                    mutableListOf<JSONObject>(),
                    "",
                    "Online",
                    FactoryStyle.GREEN,
                    true,
                    false,
                    now,
                )
            val node =
                nodes
                    .stream()
                    .filter { n: Infrastructure.Node -> n.kind == Infrastructure.Kind.RUNNER }
                    .findFirst()
                    .orElseThrow()
            assertEquals("Offline", node.status)
            assertEquals(FactoryStyle.MUTED.toLong(), node.color.toLong())
            assertEquals(FactoryStyle.MUTED.toLong(), node.linkColor.toLong())
            assertFalse(node.working)
            val item =
                ConnectionHeader.items(
                        presence,
                        presence,
                        sync,
                        null,
                        true,
                        "Online",
                        FactoryStyle.GREEN,
                        now,
                    )
                    .get(1)
            assertEquals(FactoryStyle.MUTED.toLong(), item.color.toLong())
            assertEquals(
                FactoryStyle.MUTED.toLong(),
                requireNotNull(item.info.component).color.toLong(),
            )
            assertEquals("Offline", requireNotNull(item.info.component).status)
        }
    }

    @Test
    fun componentTooltipsSeparateStatusVersionSyncResourcesAndOnlyRealActivity() {
        val usage =
            JSONObject()
                .put("process_memory_bytes", 358L * 1024 * 1024)
                .put("own_process_memory_bytes", 98L * 1024 * 1024)
                .put("process_cpu_percent", 12)
                .put("host_cpu_percent", 30)
                .put("host_memory_used_bytes", 6L * 1024 * 1024 * 1024)
                .put("host_memory_total_bytes", 16L * 1024 * 1024 * 1024)
        val runner =
            JSONObject()
                .put("id", "r")
                .put("name", "Runner")
                .put("version", "2.3")
                .put("connection", "online")
                .put("last_seen_unix_ms", 1000)
                .put("resources", usage)
                .put("opencode", JSONObject().put("status", "ready"))
        val presence =
            JSONObject()
                .put("server_version", "1.2")
                .put("server_resources", usage)
                .put("runners", JSONArray().put(runner))
                .put("runner_activity", JSONObject())
        val sync = ProjectSync(null, null, false)
        val items =
            ConnectionHeader.items(
                presence,
                presence,
                sync,
                null,
                true,
                "Online",
                FactoryStyle.GREEN,
                1000,
            )
        val info = items.get(1).info
        assertEquals("2.3", info.description)
        assertEquals("Online", requireNotNull(info.component).status)
        assertEquals(FactoryStyle.GREEN.toLong(), requireNotNull(info.component).color.toLong())
        assertEquals("", requireNotNull(info.component).activity)
        assertEquals("", requireNotNull(info.component).sync)
        assertEquals("", requireNotNull(info.component).notes)
        assertEquals(
            mutableListOf<String>(
                "CPU 12 % · RAM 358 MiB",
                "Host: CPU 30 % · RAM 6.0 GiB / 16.0 GiB",
            ),
            requireNotNull(info.component).resources,
        )
        assertEquals(
            requireNotNull(info.component).resources,
            requireNotNull(items.get(0).info.component).resources,
        )
        assertFalse(info.plainText().contains("Aktion"))
        assertFalse(info.plainText().contains("Leerlauf"))
        runner.put("release_running", true)
        assertEquals(
            "Release läuft",
            requireNotNull(
                    ConnectionHeader.items(
                            presence,
                            presence,
                            sync,
                            null,
                            true,
                            "Online",
                            FactoryStyle.GREEN,
                            1000,
                        )
                        .get(1)
                        .info
                        .component
                )
                .activity,
        )
        val offline =
            ConnectionHeader.items(
                presence,
                presence,
                sync,
                null,
                false,
                "Verbinde...",
                FactoryStyle.BLUE,
                1000,
            )
        assertEquals(
            FactoryStyle.BLUE.toLong(),
            requireNotNull(offline.get(0).info.component).color.toLong(),
        )
        assertEquals("1.2", offline.get(0).info.description)
        assertEquals("Offline", requireNotNull(offline.get(1).info.component).status)
        assertEquals(
            FactoryStyle.MUTED.toLong(),
            requireNotNull(offline.get(1).info.component).color.toLong(),
        )
        assertEquals(
            mutableListOf<String>("RAM: Stand veraltet"),
            requireNotNull(offline.get(1).info.component).resources,
        )
    }

    @Test
    fun showsFactoryAndEveryRunnerWithoutLocalCopies() {
        val runners = JSONArray()
        for (i in 0..11) runners.put(
            JSONObject()
                .put("id", "r" + i)
                .put("name", "Runner " + i)
                .put("version", "2.3")
                .put("location", if (i == 0) "server" else "local")
                .put("connection", if (i == 11) "offline" else "online")
                .put("last_seen_unix_ms", 1000)
                .put(
                    "project_sync_status",
                    JSONObject()
                        .put("p", JSONObject().put("applied", "head").put("confirmed", true)),
                )
        )
        val copies = JSONArray()
        for (i in 0..7) copies.put(
            JSONObject()
                .put("desktop", "c" + i)
                .put("name", "Copy " + i)
                .put("path", "/work/" + i)
                .put("fresh", true)
                .put("commit", "head")
                .put("phase", if (i == 7) "syncing" else "idle")
        )
        val snapshot =
            JSONObject()
                .put("server_version", "1.2")
                .put("server_capabilities", JSONArray().put(ProjectSync.TARGETS_CAPABILITY))
                .put("runners", runners)
                .put("runner_activity", JSONObject().put("r1", JSONObject().put("running", 1)))
        val sync =
            ProjectSync.fromStatus(
                JSONObject()
                    .put("state", JSONObject().put("head", "head"))
                    .put("runners", runners)
                    .put("copies", JSONObject().put("entries", copies)),
                "p",
                true,
            )
        val items =
            ConnectionHeader.items(
                snapshot,
                snapshot,
                sync,
                "p",
                true,
                "Verbunden",
                FactoryStyle.GREEN,
                1000,
            )
        assertEquals(13, items.size.toLong())
        assertEquals("factory", items.get(0).key)
        assertEquals("1.2", items.get(0).detail)
        assertEquals(ProjectSync.Status.CURRENT, items.get(0).sync)
        assertEquals(ProjectSync.Status.CURRENT, items.get(1).sync)
        assertEquals(R.drawable.ic_cpu.toLong(), items.get(1).icon.toLong())
        assertEquals(R.drawable.ic_cpu.toLong(), items.get(2).icon.toLong())
        assertEquals(FactoryStyle.GREEN.toLong(), items.get(2).color.toLong())
        assertEquals(ProjectSync.Status.OFFLINE, items.get(12).sync)
        assertTrue(
            items.stream().noneMatch { item: ConnectionHeader.Item -> item.key.startsWith("cop") }
        )
        val offline =
            ConnectionHeader.items(
                snapshot,
                snapshot,
                sync,
                "p",
                false,
                "Verbinde...",
                FactoryStyle.BLUE,
                1000,
            )
        assertTrue(
            offline.stream().allMatch { item: ConnectionHeader.Item ->
                item.sync == ProjectSync.Status.OFFLINE
            }
        )
        assertEquals("Verbinde...", offline.get(0).detail)
    }

    @Test
    fun supportsMenuBeforeSnapshotAndWithoutSelectedProject() {
        val items =
            ConnectionHeader.items(
                null,
                null,
                ProjectSync(null, null, false),
                null,
                false,
                "Nicht verbunden",
                FactoryStyle.MUTED,
                1000,
            )
        assertEquals(1, items.size.toLong())
        assertEquals("factory", items.get(0).key)
        assertNull(items.get(0).sync)
        assertTrue(items.get(0).hint().contains("Nicht verbunden"))
    }

    @Test
    fun missingEmptyAndFailedCopyReadsNeverAddHeaderPlaceholders() {
        val snapshot =
            JSONObject().put("server_capabilities", JSONArray().put(ProjectSync.TARGETS_CAPABILITY))
        for (online in booleanArrayOf(false, true)) {
            for (state in 0..2) {
                val view = JSONObject().put("copies_read_failed", state == 2)
                if (state != 0) view.put("copies", JSONObject().put("entries", JSONArray()))
                val sync = ProjectSync.fromStatus(view, "p", online)
                val items =
                    ConnectionHeader.items(
                        snapshot,
                        snapshot,
                        sync,
                        "p",
                        online,
                        "Verbunden",
                        FactoryStyle.GREEN,
                        1000,
                    )
                assertEquals(1, items.size.toLong())
                assertEquals("factory", items.get(0).key)
            }
        }
    }

    @Test
    fun copyStatusMatchesSyncPageForAllPhasesAndStaleReports() {
        val sync =
            ProjectSync.fromStatus(
                JSONObject().put("state", JSONObject().put("head", "head")),
                "p",
                true,
            )
        val copy = JSONObject().put("fresh", true).put("commit", "head")
        assertEquals(ProjectSync.Status.CURRENT, sync.copyStatus(copy, true))
        copy.put("phase", "local_changes")
        assertEquals(ProjectSync.Status.LOCAL_CHANGES, sync.copyStatus(copy, true))
        copy.put("phase", "unavailable")
        assertEquals(ProjectSync.Status.UNAVAILABLE, sync.copyStatus(copy, true))
        copy.put("phase", "syncing")
        assertEquals(ProjectSync.Status.RUNNING, sync.copyStatus(copy, true))
        copy.put("fresh", false)
        assertEquals(ProjectSync.Status.COPY_OFFLINE, sync.copyStatus(copy, true))
        copy.put("fresh", true).put("phase", "idle").put("commit", "old")
        assertEquals(ProjectSync.Status.LOCAL_BEHIND, sync.copyStatus(copy, true))
        copy.put("phase", "waiting")
        assertEquals(ProjectSync.Status.CHECKOUT_WAITING, sync.copyStatus(copy, true))
    }
}
