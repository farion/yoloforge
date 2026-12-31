package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RunnerWorkTest {
    @Test
    fun fallbackExcludesSupersededClosedStoppedAndReassignedWork() {
        val snapshot =
            JSONObject(
                """{"runners":[{"id":"r","connection":"online","last_seen_unix_ms":100000}],
                "commands":[
                    {"id":"current","runner_id":"r","kind":"run_agent","state":"accepted","stream_id":"open","ownership_epoch":2},
                    {"id":"old","runner_id":"r","kind":"run_agent","state":"accepted","created_unix_ms":1},
                    {"id":"finished","kind":"run_agent","state":"succeeded","created_unix_ms":2,"agent_spec":{"continuation":{"root_command_id":"old"}}},
                    {"id":"closed","runner_id":"r","kind":"run_agent","state":"pending"},
                    {"id":"stopped","runner_id":"r","kind":"run_agent","state":"accepted"},
                    {"id":"held","runner_id":"r","kind":"checkpoint","state":"pending","stream_id":"held"},
                    {"id":"stale","runner_id":"r","kind":"run_agent","state":"accepted","stream_id":"open","ownership_epoch":1},
                    {"id":"moved","runner_id":"r","kind":"run_agent","state":"accepted","stream_id":"other","ownership_epoch":2}
                ],
                "streams":[{"id":"open","runner_id":"r","ownership_epoch":2},{"id":"other","runner_id":"new","ownership_epoch":2}],
                "session_closures":[{"root_command_id":"closed"}],
                "runtime_terminations":[{"command_id":"stopped"}],
                "controls":[{"stream_id":"open","state":"released"},{"stream_id":"held","state":"paused"}]
            }"""
            )
        fun activity() =
            Infrastructure.nodes(snapshot, emptyList(), "", "Online", 0, true, false, 100100)
        assertEquals("1 aktiv", activity().last().activity)
        snapshot.put("runner_activity", JSONObject("""{"r":{"waiting":2,"queued":3}}"""))
        val reported = activity()
        assertEquals("2 warten auf Antwort · 3 eingereiht", reported.first().activity)
        assertEquals(reported.first().activity, reported.last().activity)
    }

    @Test
    fun onlyCurrentQuestionsThatStillNeedAnAnswerCount() {
        val snapshot =
            JSONObject(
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
                
                """
                    .trimIndent()
            )
        val nodes =
            Infrastructure.nodes(
                snapshot,
                mutableListOf<JSONObject>(),
                "",
                "Online",
                0,
                true,
                false,
                100100,
            )
        assertTrue(nodes.get(0).facts.contains("1 aktiv · 1 wartet auf Antwort"))
        assertEquals("1 aktiv · 1 wartet auf Antwort", nodes.get(2).activity)
    }

    @Test
    fun checkpointAndSyncMarkTheRunnerWhileHealthChecksAndWaitingDoNot() {
        val snapshot =
            JSONObject(
                """
                {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000,
                             "opencode":{"status":"unavailable"}}],
                 "commands":[{"id":"save","kind":"checkpoint","runner_id":"laptop","state":"accepted"},
                             {"id":"check","kind":"check_open_code","runner_id":"laptop","state":"accepted"},
                             {"id":"next","kind":"target_git","runner_id":"laptop","state":"pending"},
                             {"id":"ask","kind":"run_agent","runner_id":"laptop","state":"accepted"}],
                 "questions":[{"command_id":"ask","state":"pending"}]}
                
                """
                    .trimIndent()
            )
        val nodes =
            Infrastructure.nodes(
                snapshot,
                mutableListOf<JSONObject>(),
                "",
                "Online",
                0,
                true,
                false,
                100100,
            )
        assertTrue(nodes.get(2).working)
        assertEquals("1 aktiv · 1 wartet auf Antwort · 1 eingereiht", nodes.get(2).activity)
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
                    100100,
                )
                .get(2)
                .working
        )

        val runner = snapshot.getJSONArray("runners").getJSONObject(0)
        runner.put("project_sync_status", JSONObject("{\"other\":{\"syncing\":true}}"))
        assertTrue(Infrastructure.runner(runner, true).working)
        assertEquals(
            listOf("Sync läuft"),
            Infrastructure.runnerDetails(snapshot, "laptop", true).work.lines,
        )
        assertFalse(Infrastructure.runner(runner, false).working)
    }

    @Test
    fun operationalFailurePreservesAvailabilityAndItsDiagnosticClearsAfterRecovery() {
        val runner =
            JSONObject(
                """
                {"id":"laptop","connection":"online","last_seen_unix_ms":100000,
                 "opencode":{"status":"ready"},"issues":[
                   {"operation":"Snapshot upload","message":"HTTP 500: bundle rejected"}]}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject().put("runners", JSONArray().put(runner)).put("runner_work", JSONObject())
        val node = Infrastructure.runner(runner, true)
        assertEquals("Online", node.status)
        assertEquals(FactoryStyle.GREEN.toLong(), node.color.toLong())
        assertTrue(node.facts.any { it.contains("Snapshot upload: HTTP 500: bundle rejected") })
        assertEquals(
            mutableListOf<String>("Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected"),
            Infrastructure.runnerDetails(snapshot, "laptop", true).work.lines,
        )
        runner.put("issues", JSONArray())
        assertEquals("Online", Infrastructure.runner(runner, true).status)
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            Infrastructure.runnerDetails(snapshot, "laptop", true).work.lines,
        )
    }

    @Test
    fun showsOneOpenCodeReadNoticeAndKeepsBothTechnicalDetails() {
        val snapshot =
            JSONObject(
                """
                {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000,"issues":[
                    {"operation":"Command 123","message":"OpenCode read transport unavailable"},
                    {"operation":"Command polling and maintenance","message":"Reading session: OpenCode read transport unavailable"},
                    {"operation":"Snapshot upload","message":"HTTP 500: bundle rejected"}]}],"runner_work":{}}
                
                """
                    .trimIndent()
            )
        val work = Infrastructure.runnerDetails(snapshot, "laptop", true).work
        assertEquals(
            mutableListOf<String>(
                RunnerWork.OPENCODE_READ_NOTICE,
                "Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected",
            ),
            work.lines,
        )
        assertEquals(
            mutableListOf<String>(
                "Command 123: OpenCode read transport unavailable",
                "Command polling and maintenance: Reading session: OpenCode read transport unavailable",
            ),
            work.entries.first().details!!.lines(),
        )
    }

    @Test
    fun deliveryWaitKeepsItsDiagnosticsWithoutChangingAvailability() {
        val runner =
            JSONObject(
                """
                {"id":"laptop","connection":"online","last_seen_unix_ms":100000,
                 "opencode":{"status":"ready"},"issues":[
                   {"operation":"Result delivery 123","message":"Factory nicht erreichbar"}]}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject().put("runners", JSONArray().put(runner)).put("runner_work", JSONObject())
        val observations = Infrastructure.Observations()
        observations.open("factory", snapshot)
        val node = Infrastructure.runner(runner, true)
        assertEquals("Online", node.status)
        assertEquals(FactoryStyle.GREEN.toLong(), node.color.toLong())
        assertEquals(FactoryStyle.GREEN.toLong(), node.linkColor.toLong())
        val work = observations.runnerDetails("laptop", true).work
        assertEquals(
            mutableListOf<String>(
                RunnerWork.RESULT_DELIVERY_PENDING + "\n" + RunnerWork.RESULT_DELIVERY_NOTICE
            ),
            work.lines,
        )
        assertEquals(
            mutableListOf<String>("Result delivery 123: Factory nicht erreichbar"),
            work.entries.first().details!!.lines(),
        )
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            requireNotNull(observations.runnerDetails("laptop", true).availability).color.toLong(),
        )
        runner
            .getJSONArray("issues")
            .put(
                JSONObject()
                    .put("operation", "Command 456")
                    .put("message", "Workspace storage full")
                    .put("retrying", false)
            )
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true).color.toLong(),
        )
        runner.getJSONArray("issues").remove(0)
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true).color.toLong(),
        )
        runner.put("issues", JSONArray())
        observations.update("factory", snapshot, null)
        assertEquals("Online", Infrastructure.runner(runner, true).status)
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true).color.toLong(),
        )
        assertEquals(
            "Online",
            requireNotNull(observations.runnerDetails("laptop", true).availability).status,
        )
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerDetails("laptop", true).work.lines,
        )
        assertNull(observations.runnerDetails("laptop", true).work.entries.single().details)
    }

    @Test
    fun legacyDeliveryAndRetriesPreserveAvailabilityAndRetainStoppedErrors() {
        val runner =
            JSONObject(
                """
                {"id":"windows","connection":"online","last_seen_unix_ms":100000,"issues":[
                  {"operation":"Result delivery 123","message":"Factory nicht erreichbar"},
                  {"operation":"Command 123","message":"Uploading snapshot bundle for command 123: Factory nicht erreichbar"}]}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject().put("runners", JSONArray().put(runner)).put("runner_work", JSONObject())
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true).color.toLong(),
        )
        val work = Infrastructure.runnerDetails(snapshot, "windows", true).work
        assertEquals(2, work.entries.first().details!!.lines().size.toLong())
        assertEquals(
            mutableListOf<String>(
                RunnerWork.RESULT_DELIVERY_PENDING + "\n" + RunnerWork.RESULT_DELIVERY_NOTICE
            ),
            work.lines,
        )
        // The first attempt alone, from an older runner, is also retryable.
        runner.getJSONArray("issues").remove(0)
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true).color.toLong(),
        )
        for (operation in
            mutableListOf<String>(
                "Original input cleanup",
                "Agent session deletion",
                "Direct cleanup",
                "Input file cleanup",
                "Session archive import",
                "Runner maintenance",
                "Command 789",
                "Command receive",
                "Command wait 123",
            )) {
            val message = "Factory nicht erreichbar"
            runner.put(
                "issues",
                JSONArray().put(JSONObject().put("operation", operation).put("message", message)),
            )
            assertEquals(
                operation,
                FactoryStyle.GREEN.toLong(),
                Infrastructure.runner(runner, true).color.toLong(),
            )
            assertFalse(
                Infrastructure.runnerDetails(snapshot, "windows", true)
                    .work
                    .lines
                    .get(0)
                    .startsWith("Fehlerhaft")
            )
        }
        runner
            .getJSONArray("issues")
            .put(
                JSONObject()
                    .put("operation", "Command 456")
                    .put("message", "Workspace storage full")
                    .put("retrying", false)
            )
        assertEquals(
            FactoryStyle.GREEN.toLong(),
            Infrastructure.runner(runner, true).color.toLong(),
        )
    }

    @Test
    fun retryAndStoppedRecoveryDiagnosticsNeverRecolorAnAvailableRunner() {
        val runner =
            JSONObject(
                """
                {"id":"laptop","connection":"online","last_seen_unix_ms":100000,"opencode":{"status":"ready"}}
                
                """
                    .trimIndent()
            )
        for (operation in
            mutableListOf<String>(
                "Command receive",
                "Command wait 123",
                "Command 123",
                "New retry operation",
                "Result delivery 123",
            )) {
            val issue =
                JSONObject().put("operation", operation).put("message", "Factory nicht erreichbar")
            if (operation == "New retry operation") issue.put("retrying", true)
            for (attempt in 0..99) {
                runner.put("issues", JSONArray().put(issue))
                assertEquals(
                    FactoryStyle.GREEN.toLong(),
                    Infrastructure.runner(runner, true).color.toLong(),
                )
                assertEquals(
                    FactoryStyle.GREEN.toLong(),
                    Infrastructure.runner(runner, true).linkColor.toLong(),
                )
                runner.put("issues", JSONArray())
                assertEquals(
                    FactoryStyle.GREEN.toLong(),
                    Infrastructure.runner(runner, true).color.toLong(),
                )
            }
            issue.put("retrying", false)
            runner.put("issues", JSONArray().put(issue))
            assertEquals(
                FactoryStyle.GREEN.toLong(),
                Infrastructure.runner(runner, true).color.toLong(),
            )
            val snapshot =
                JSONObject()
                    .put("runners", JSONArray().put(runner))
                    .put("runner_work", JSONObject())
            assertTrue(
                Infrastructure.runnerDetails(snapshot, "laptop", true)
                    .work
                    .lines
                    .get(0)
                    .startsWith("Fehlerhaft")
            )
        }
    }

    @Test
    fun showsGlobalWorkForOnlyTheSelectedRunnerAndClearsItOnRefresh() {
        val navigation = JSONObject("{\"commands\":[]}")
        val presence =
            JSONObject(
                """
                {"runners":[{"id":"hetzner","connection":"online","last_seen_unix_ms":100000,
                              "release_running":true,"project_sync_status":{"p":{"syncing":true}}},
                            {"id":"laptop","connection":"online","last_seen_unix_ms":100000}],
                 "runner_work":{"hetzner":[{"kind":"run_agent","role":"reviewer","project":"Other project",
                                             "intent_key":"OTHER-42","title":"Read me"}]}}
                
                """
                    .trimIndent()
            )
        val observations = Infrastructure.Observations()
        observations.open("https://factory.example", navigation)
        val live = Infrastructure.withPresence(navigation, presence)
        observations.update("https://factory.example", live, null)
        assertEquals(
            mutableListOf<String>(
                "Release läuft",
                "Sync läuft",
                "Reviewer · Other project · OTHER-42 · Read me",
            ),
            observations.runnerDetails("hetzner", true).work.lines,
        )
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerDetails("laptop", true).work.lines,
        )
        assertEquals(
            mutableListOf<String>("Keine Verbindung zur Factory."),
            observations.runnerDetails("hetzner", false).work.lines,
        )
        presence.put("runner_work", JSONObject())
        presence.getJSONArray("runners").getJSONObject(0).remove("release_running")
        presence.getJSONArray("runners").getJSONObject(0).remove("project_sync_status")
        observations.update(
            "https://factory.example",
            Infrastructure.withPresence(live, presence),
            null,
        )
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerDetails("hetzner", true).work.lines,
        )
        presence.remove("runner_work")
        presence.put("runner_activity", JSONObject("{\"hetzner\":{\"running\":1}}"))
        observations.update(
            "https://factory.example",
            Infrastructure.withPresence(live, presence),
            null,
        )
        assertEquals(
            mutableListOf<String>("Keine laufenden Tätigkeiten."),
            observations.runnerDetails("hetzner", true).work.lines,
        )
    }
}
