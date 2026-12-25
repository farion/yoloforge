package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class RunnerWorkTest {
    @Test
    fun onlyCurrentQuestionsThatStillNeedAnAnswerCount() {
        val snapshot = JSONObject(
            """
            {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000}],
             "commands":[
               {"id":"old","runner_id":"laptop","kind":"run_agent","state":"accepted",
                "created_unix_ms":1,"agent_progress":{"phase":"waiting_input"}},
               {"id":"now","runner_id":"laptop","kind":"run_agent","state":"accepted",
                "created_unix_ms":2,"agent_spec":{"continuation":{"root_command_id":"old"}},"agent_progress":{"phase":"running"}},
               {"id":"delivery","runner_id":"laptop","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}},
               {"id":"automation","runner_id":"laptop","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}},
               {"id":"ask","runner_id":"laptop","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}}],
             "questions":[{"command_id":"old","state":"pending"},
                          {"command_id":"delivery","state":"answer_queued"},
                          {"command_id":"automation","state":"pending","orchestration_note":"automation pending"},
                          {"command_id":"ask","state":"pending"}]}
            
            """.trimIndent()
        )
        val nodes = Infrastructure.nodes(
            snapshot,
            mutableListOf<JSONObject>(),
            "",
            "Online",
            0,
            true,
            false,
            100100
        )
        assertTrue(nodes.get(0).facts().contains("1 aktiv · 1 wartet auf Antwort"))
        assertEquals("1 aktiv · 1 wartet auf Antwort",nodes.get(2).activity())
    }

    @Test
    fun checkpointAndSyncMarkTheRunnerWhileHealthChecksAndWaitingDoNot() {
        val snapshot = JSONObject(
            """
            {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000,
                         "opencode":{"status":"unavailable"}}],
             "commands":[{"id":"save","kind":"checkpoint","runner_id":"laptop","state":"accepted"},
                         {"id":"check","kind":"check_open_code","runner_id":"laptop","state":"accepted"},
                         {"id":"next","kind":"target_git","runner_id":"laptop","state":"pending"},
                         {"id":"ask","kind":"run_agent","runner_id":"laptop","state":"accepted"}],
             "questions":[{"command_id":"ask","state":"pending"}]}
            
            """.trimIndent()
        )
        val nodes = Infrastructure.nodes(
            snapshot,
            mutableListOf<JSONObject>(),
            "",
            "Online",
            0,
            true,
            false,
            100100
        )
        assertTrue(nodes.get(2).working())
        assertEquals("1 aktiv · 1 wartet auf Antwort · 1 eingereiht",nodes.get(2).activity())
        snapshot.getJSONArray("commands").getJSONObject(0).put("state", "succeeded")
        assertFalse(
            Infrastructure.nodes(
                snapshot,
                mutableListOf<JSONObject>(),
                "",
                "Online",
                0,
                true,
                false,
                100100
            ).get(2).working()
        )

        val runner = snapshot.getJSONArray("runners").getJSONObject(0)
        runner.put("project_sync_status", JSONObject("{\"other\":{\"syncing\":true}}"))
        assertTrue(Infrastructure.runner(runner, true, 100100).working())
        assertTrue(Infrastructure.runner(runner, true, 100100).facts().contains("Sync läuft"))
        assertFalse(Infrastructure.runner(runner, false, 100100).working())
    }

    @Test
    fun operationalFailurePreservesAvailabilityAndItsDiagnosticClearsAfterRecovery() {
        val runner = JSONObject(
            """
            {"id":"laptop","connection":"online","last_seen_unix_ms":100000,
             "opencode":{"status":"ready"},"issues":[
               {"operation":"Snapshot upload","message":"HTTP 500: bundle rejected"}]}
            
            """.trimIndent()
        )
        val snapshot = JSONObject().put("runners", JSONArray().put(runner))
            .put("runner_work", JSONObject())
        val node = Infrastructure.runner(runner, true, 100100)
        assertEquals("Online", node.status())
        assertEquals(FactoryStyle.GREEN.toLong(), node.color().toLong())
        assertTrue(node.facts().any { it.contains("Snapshot upload: HTTP 500: bundle rejected") })
        assertEquals(
            mutableListOf<String>("Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected"),
            Infrastructure.runnerWork(snapshot, "laptop", true, 100100).lines()
        )
        runner.put("issues", JSONArray())
        assertEquals("Online", Infrastructure.runner(runner, true, 100100).status())
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            Infrastructure.runnerWork(snapshot, "laptop", true, 100100).lines()
        )
    }

    @Test
    fun showsOneOpenCodeReadNoticeAndKeepsBothTechnicalDetails() {
        val snapshot = JSONObject(
            """
            {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000,"issues":[
                {"operation":"Command 123","message":"OpenCode read transport unavailable"},
                {"operation":"Command polling and maintenance","message":"Reading session: OpenCode read transport unavailable"},
                {"operation":"Snapshot upload","message":"HTTP 500: bundle rejected"}]}],"runner_work":{}}
            
            """.trimIndent()
        )
        val work = Infrastructure.runnerWork(snapshot, "laptop", true, 100100)
        assertEquals(
            mutableListOf<String>(
                Infrastructure.OPENCODE_READ_NOTICE,
                "Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected"
            ), work.lines()
        )
        assertEquals(
            mutableListOf<String>(
                "Command 123: OpenCode read transport unavailable",
                "Command polling and maintenance: Reading session: OpenCode read transport unavailable"
            ), work.readFailures()
        )
    }

    @Test
    fun deliveryWaitKeepsItsDiagnosticsWithoutChangingAvailability() {
        val runner = JSONObject(
            """
            {"id":"laptop","connection":"online","last_seen_unix_ms":100000,
             "opencode":{"status":"ready"},"issues":[
               {"operation":"Result delivery 123","message":"Factory nicht erreichbar"}]}
            
            """.trimIndent()
        )
        val snapshot = JSONObject().put("runners", JSONArray().put(runner))
            .put("runner_work", JSONObject())
        val observations = Infrastructure.Observations()
        observations.open("factory", snapshot)
        val node = Infrastructure.runner(runner, true, 100100)
        assertEquals("Online", node.status())
        assertEquals(FactoryStyle.GREEN.toLong(), node.color().toLong())
        assertEquals(FactoryStyle.GREEN.toLong(), node.linkColor().toLong())
        val work = observations.runnerWork("laptop", true, 100100)
        assertEquals(
            mutableListOf<String>(Infrastructure.RESULT_DELIVERY_PENDING + "\n" + Infrastructure.RESULT_DELIVERY_NOTICE),
            work.lines()
        )
        assertEquals(
            mutableListOf<String>("Result delivery 123: Factory nicht erreichbar"),
            work.deliveryFailures()
        )
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            requireNotNull(observations.runnerNode("laptop", true, 100100)).color().toLong()
        )
        runner.getJSONArray("issues").put(
            JSONObject().put("operation", "Command 456").put("message", "Workspace storage full")
                .put("retrying", false)
        )
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true, 100100).color().toLong()
        )
        runner.getJSONArray("issues").remove(0)
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true, 100100).color().toLong()
        )
        runner.put("issues", JSONArray())
        observations.update("factory", snapshot, null)
        assertEquals("Online", Infrastructure.runner(runner, true, 100100).status())
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true, 100100).color().toLong()
        )
        assertEquals("Online", requireNotNull(observations.runnerNode("laptop", true, 100100)).status())
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerWork("laptop", true, 100100).lines()
        )
        assertTrue(observations.runnerWork("laptop", true, 100100).deliveryFailures().isEmpty())
    }

    @Test
    fun legacyDeliveryAndRetriesPreserveAvailabilityAndRetainStoppedErrors() {
        val runner = JSONObject(
            """
            {"id":"windows","connection":"online","last_seen_unix_ms":100000,"issues":[
              {"operation":"Result delivery 123","message":"Factory nicht erreichbar"},
              {"operation":"Command 123","message":"Uploading snapshot bundle for command 123: Factory nicht erreichbar"}]}
            
            """.trimIndent()
        )
        val snapshot = JSONObject().put("runners", JSONArray().put(runner))
            .put("runner_work", JSONObject())
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true, 100100).color().toLong()
        )
        val work = Infrastructure.runnerWork(snapshot, "windows", true, 100100)
        assertEquals(2, work.deliveryFailures().size.toLong())
        assertEquals(
            mutableListOf<String>(Infrastructure.RESULT_DELIVERY_PENDING + "\n" + Infrastructure.RESULT_DELIVERY_NOTICE),
            work.lines()
        )
        // The first attempt alone, from an older runner, is also retryable.
        runner.getJSONArray("issues").remove(0)
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true, 100100).color().toLong()
        )
        for (operation in mutableListOf<String>(
            "Original input cleanup", "Agent session deletion", "Direct cleanup",
            "Input file cleanup", "Session archive import", "Runner maintenance", "Command 789",
            "Command receive", "Command wait 123"
        )) {
            val message = "Factory nicht erreichbar"
            runner.put(
                "issues",
                JSONArray().put(JSONObject().put("operation", operation).put("message", message))
            )
            assertEquals(
                operation,
                FactoryStyle.GREEN.toLong(),
                Infrastructure.runner(runner, true, 100100).color().toLong()
            )
            assertFalse(
                Infrastructure.runnerWork(snapshot, "windows", true, 100100).lines().get(0)
                    .startsWith("Fehlerhaft")
            )
        }
        runner.getJSONArray("issues").put(
            JSONObject().put("operation", "Command 456").put("message", "Workspace storage full")
                .put("retrying", false)
        )
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true, 100100).color().toLong()
        )
    }

    @Test
    fun retryAndStoppedRecoveryDiagnosticsNeverRecolorAnAvailableRunner() {
        val runner = JSONObject(
            """
            {"id":"laptop","connection":"online","last_seen_unix_ms":100000,"opencode":{"status":"ready"}}
            
            """.trimIndent()
        )
        for (operation in mutableListOf<String>(
            "Command receive", "Command wait 123", "Command 123", "New retry operation",
            "Result delivery 123"
        )) {
            val issue =
                JSONObject().put("operation", operation).put("message", "Factory nicht erreichbar")
            if (operation == "New retry operation") issue.put("retrying", true)
            for (attempt in 0..99) {
                runner.put("issues", JSONArray().put(issue))
                assertEquals(
                    FactoryStyle.GREEN.toLong(),
                    Infrastructure.runner(runner, true, 100100).color().toLong()
                )
                assertEquals(
                    FactoryStyle.GREEN.toLong(),
                    Infrastructure.runner(runner, true, 100100).linkColor().toLong()
                )
                runner.put("issues", JSONArray())
                assertEquals(
                    FactoryStyle.GREEN.toLong(),
                    Infrastructure.runner(runner, true, 100100).color().toLong()
                )
            }
            issue.put("retrying", false)
            runner.put("issues", JSONArray().put(issue))
            assertEquals(
                FactoryStyle.GREEN.toLong(),
                Infrastructure.runner(runner, true, 100100).color().toLong()
            )
            assertFalse(Infrastructure.isResultDeliveryIssue(issue))
            val snapshot = JSONObject().put("runners", JSONArray().put(runner))
                .put("runner_work", JSONObject())
            assertTrue(
                Infrastructure.runnerWork(snapshot, "laptop", true, 100100).lines().get(0)
                    .startsWith("Fehlerhaft")
            )
        }
    }

    @Test
    fun showsGlobalWorkForOnlyTheSelectedRunnerAndClearsItOnRefresh() {
        val navigation = JSONObject("{\"commands\":[]}")
        val presence = JSONObject(
            """
            {"runners":[{"id":"hetzner","connection":"online","last_seen_unix_ms":100000,
                          "release_running":true,"project_sync_status":{"p":{"syncing":true}}},
                        {"id":"laptop","connection":"online","last_seen_unix_ms":100000}],
             "runner_work":{"hetzner":[{"kind":"run_agent","role":"reviewer","project":"Other project",
                                         "intent_key":"OTHER-42","title":"Read me"}]}}
            
            """.trimIndent()
        )
        val observations = Infrastructure.Observations()
        observations.open("https://factory.example", navigation)
        val live = Infrastructure.withPresence(navigation, presence)
        observations.update("https://factory.example", live, null)
        assertEquals(
            mutableListOf<String>(
                "Release läuft",
                "Sync läuft",
                "Reviewer · Other project · OTHER-42 · Read me"
            ),
            observations.runnerWork("hetzner", true, 100100).lines()
        )
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerWork("laptop", true, 100100).lines()
        )
        assertEquals(
            mutableListOf<String>("Keine Verbindung zur Factory."),
            observations.runnerWork("hetzner", false, 100100).lines()
        )
        presence.put("runner_work", JSONObject())
        presence.getJSONArray("runners").getJSONObject(0).remove("release_running")
        presence.getJSONArray("runners").getJSONObject(0).remove("project_sync_status")
        observations.update(
            "https://factory.example",
            Infrastructure.withPresence(live, presence),
            null
        )
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerWork("hetzner", true, 100100).lines()
        )
        presence.remove("runner_work")
        presence.put("runner_activity", JSONObject("{\"hetzner\":{\"running\":1}}"))
        observations.update(
            "https://factory.example",
            Infrastructure.withPresence(live, presence),
            null
        )
        assertEquals(
            mutableListOf<String>("Laufende Agentenaufträge werden geladen …"),
            observations.runnerWork("hetzner", true, 100100).lines()
        )
        val fallback =
            Infrastructure.readLegacyWork("hetzner", Api.ViewReader { query: JSONObject? ->
                assertEquals("infrastructure", requireNotNull(query).getString("view"))
                if (!requireNotNull(query).has("before_sequence")) return@ViewReader JSONObject(
                    """
                {"next_sequence":12,"snapshot":{"boot_id":"factory","commands":[
                    {"id":"other","runner_id":"laptop","kind":"run_agent","state":"accepted"},
                    {"id":"waiting","runner_id":"hetzner","kind":"run_agent","state":"accepted",
                     "agent_progress":{"phase":"waiting_input"}}]}}
                
                """.trimIndent()
                )
                assertEquals(12, requireNotNull(query).getLong("before_sequence"))
                JSONObject(
                    """
                {"snapshot":{"boot_id":"factory","commands":[
                    {"id":"job","runner_id":"hetzner","kind":"run_agent","state":"accepted",
                     "intent_key":"OTHER-42","stream_id":"stream","agent_spec":{"role":"reviewer"}}],
                    "streams":[{"id":"stream","project_id":"other"}],"projects":[{"id":"other","name":"Other project"}]}}
                
                """.trimIndent()
                )
            })
        val legacy =
            Infrastructure.withPresence(navigation, presence).put("_legacy_runner_work", fallback)
        observations.update("https://factory.example", legacy, null)
        assertEquals(
            mutableListOf<String>("Reviewer · Other project · OTHER-42"),
            observations.runnerWork("hetzner", true, 100100).lines()
        )
        observations.update(
            "https://factory.example",
            legacy.put("_legacy_runner_work", JSONArray()),
            null
        )
        assertEquals(
            mutableListOf<String>("Für die vollständige Auftragsliste ist ein Factory-Server-Update erforderlich."),
            observations.runnerWork("hetzner", true, 100100).lines()
        )
    }
}
