package dev.yoloforge.mobile

import java.util.ArrayList
import java.util.stream.Collectors
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ProjectAutomationTest {
    @Test
    fun cleanupSnapshotsAreNotNewEventsOnLoadReloadOrRestart() {
        val old = "Session ses_old: OpenCode HTTP 503; Zugriff prüfen"
        assertFalse(ProjectAutomation.newCleanupError(null, old))
        assertFalse(ProjectAutomation.newCleanupError(old, old))
        assertFalse(ProjectAutomation.newCleanupError(null, old)) // process restart
        assertFalse(ProjectAutomation.newCleanupError(old, ""))
        assertTrue(ProjectAutomation.newCleanupError("", old))
        assertTrue(ProjectAutomation.newCleanupError(old, "Session ses_other: offene Eingaben"))
    }

    @Test
    fun cleanupDiscardsCachedHistoryAndIgnoresLatePages() {
        val list = ProjectAutomation.TaskList()
        val old = JSONObject().put("tasks", JSONArray().put(task(7, "old", "integrated")))
        assertEquals(
            1,
            list.update(
                old,
                ProjectAutomation.timeline(old),
                mutableListOf<ConversationHistory.Message>()
            ).size.toLong()
        )
        val cleared = JSONObject().put("cleared_through_ms", 100)
        assertTrue(
            list.update(
                cleared,
                ProjectAutomation.timeline(cleared),
                mutableListOf<ConversationHistory.Message>()
            ).isEmpty()
        )
        assertTrue(list.commands.isEmpty())
        assertTrue(
            list.update(
                old,
                ProjectAutomation.timeline(old),
                mutableListOf<ConversationHistory.Message>()
            ).isEmpty()
        )
        val fresh = JSONObject().put("cleared_through_ms", 100)
            .put("tasks", JSONArray().put(task(8, "new", "integrated")))
        assertEquals(
            1,
            list.update(
                fresh,
                ProjectAutomation.timeline(fresh),
                mutableListOf<ConversationHistory.Message>()
            ).size.toLong()
        )
        assertFalse(list.tasks.containsKey("integration/7"))
        assertTrue(list.tasks.containsKey("integration/8"))
    }

    @Test
    fun legacyGitReadsStayUnderOneSyncWithAllCommandsVisible() {
        val list = ProjectAutomation.TaskList()
        val git = JSONArray()
        for (operation in mutableListOf<String>(
            "symbolic-ref",
            "status",
            "rev-parse",
            "fetch"
        )) git.put(
            JSONObject().put("sequence", git.length() + 1)
                .put("arguments", JSONArray().put(operation))
        )
        val view = JSONObject().put("git_operations", git)
        val rows = list.update(
            view,
            ProjectAutomation.timeline(view),
            mutableListOf<ConversationHistory.Message>()
        )
        assertEquals(1, rows.size.toLong())
        assertEquals("Sync durchführen", rows.get(0).title())
        assertEquals(4, rows.get(0).steps.size.toLong())
    }

    @Test
    fun intentTitlesUseServerKeysAndNamedSyncEndpoints() {
        val a = ProjectAutomation.Task("integration/7")
        a.metadata =
            task(7, "command", "integrated").put("intent_key", "YOLO-123").put("title", "foobar")
        assertEquals("YOLO-123 „foobar“ integrieren", a.title())
        requireNotNull(a.metadata).remove("title")
        requireNotNull(a.metadata).remove("intent_key")
        requireNotNull(a.metadata).put("source", "personal/id").put("source_name", "Laptop")
        assertEquals("Sync durchführen · Laptop · #7", a.title())
        requireNotNull(a.metadata).put("source", "desktop/id").put("source_name", "Desktop (Linux)")
        assertEquals("Sync durchführen · Desktop (Linux) · #7", a.title())
        requireNotNull(a.metadata).getJSONObject("progress").put("status", "conflict")
        assertEquals("Sync reparieren · Desktop (Linux) · #7", a.title())
        requireNotNull(a.metadata).put("source", "release/id").remove("source_name")
        assertEquals("Release-Ergebnis integrieren · #7", a.title())
    }

    @Test
    fun validationTitlesNameTheIntentWithoutClaimingARepair() {
        val a = ProjectAutomation.Task("integration/7")
        a.metadata = task(7, "command", "proposed").put("intent_key", "YOLO-123")
        for (state in mutableListOf<String>("queued", "running")) {
            requireNotNull(a.metadata).getJSONObject("progress").put("validation_state", state)
            assertEquals("YOLO-123 für die Integration validieren", a.title())
        }
        requireNotNull(a.metadata).remove("intent_key")
        assertEquals("Integration #7 validieren", a.title())
        a.metadata = null
        assertEquals("Integration #7 verarbeiten", a.title())
        assertEquals("Integrator-Auftrag", ProjectAutomation.Task("command/test").title())
    }

    @Test
    fun standaloneValidationsNeverClaimToRepairSync() {
        for (state in mutableListOf<String>(
            "queued",
            "running",
            "succeeded",
            "failed",
            "script_error",
            "interrupted"
        )) {
            val view = JSONObject().put(
                "validations", JSONArray().put(
                    JSONObject()
                        .put("id", "run").put("integration", 1232).put("state", state)
                        .put("started_ms", 10)
                )
            )
            val rows = ProjectAutomation.TaskList().update(
                view,
                ProjectAutomation.timeline(view),
                mutableListOf<ConversationHistory.Message>()
            )
            assertEquals(1, rows.size.toLong())
            assertEquals("Integration #1232 validieren", rows.get(0).title())
        }
    }

    @Test
    fun syncQueueOnlyAnimatesActualWork() {
        val running = ProjectAutomation.Task("integration/7")
        running.metadata =
            task(7, "command", "proposed").put("source", "desktop/id").put("source_name", "Desktop")
        requireNotNull(running.metadata).remove("title")
        requireNotNull(running.metadata).getJSONObject("progress").put("validation_state", "running")
        val waiting = ProjectAutomation.Task("integration/8")
        waiting.metadata = JSONObject(running.metadata.toString()).put("integration", 8)
        requireNotNull(waiting.metadata).getJSONObject("progress").put("integration", 8).put("status", "queued")
            .put("working", false)
        assertNotEquals(running.title(), waiting.title())
        assertFalse(running.waiting())
        assertTrue(waiting.waiting())
        assertEquals("Wartet auf Git Merge", waiting.current())
        for (validation in mutableListOf<String>("queued", "succeeded", "interrupted")) {
            requireNotNull(waiting.metadata).getJSONObject("progress").put("status", "proposed")
                .put("validation_state", validation)
            assertTrue(waiting.waiting())
        }
        requireNotNull(waiting.metadata).getJSONObject("progress").put("blocker", "git_failed")
        assertFalse(waiting.waiting())
        requireNotNull(waiting.metadata).getJSONObject("progress").remove("blocker")
        requireNotNull(waiting.metadata).getJSONObject("progress").put("status", "integrated")
        assertFalse(waiting.waiting())
    }

    @Test
    fun lazyGitPagesStayWithTheirIntentAndDeduplicate() {
        val list = ProjectAutomation.TaskList()
        val metadata = task(7, "a", "integrated")
        list.update(
            JSONObject().put("tasks", JSONArray().put(metadata)),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>()
        )
        val git = JSONObject().put("sequence", 11).put("integration", 7).put("exit_code", 0)
            .put("arguments", JSONArray().put("merge-tree")).put("directory", "/factory")
        val page =
            JSONObject().put("git_integration", 7).put("git_operations", JSONArray().put(git))
        list.update(
            page,
            ProjectAutomation.timeline(page),
            mutableListOf<ConversationHistory.Message>()
        )
        val rows = list.update(
            page,
            ProjectAutomation.timeline(page),
            mutableListOf<ConversationHistory.Message>()
        )
        assertEquals(1, rows.size.toLong())
        assertEquals(1, rows.get(0).steps.size.toLong())
        assertTrue(rows.get(0).complete())
    }

    @Test
    fun syncRowsNameTheirSourceAndTheirActualResultCommit() {
        val a = ProjectAutomation.Task("integration/7")
        a.metadata = JSONObject().put("integration", 7).put("source", "desktop/alice")
            .put(
                "progress",
                JSONObject().put("status", "integrated").put("commit", "abcdef1234567890")
            )
        val b = ProjectAutomation.Task("integration/8")
        b.metadata = JSONObject(a.metadata.toString()).put("source", "personal/bob")
        assertEquals("Sync durchführen · alice · #7", a.title())
        assertEquals("Sync durchführen · bob · #7", b.title())
        assertNotEquals(a.title(), b.title())
        assertEquals("abcdef123456", a.current())
    }

    private fun task(id: Long, command: String?, state: String?): JSONObject {
        return JSONObject().put("integration", id).put("title", "Login " + id)
            .put("commands", JSONArray().put(command))
            .put(
                "progress",
                JSONObject().put("integration", id).put("status", state).put("working", true)
            )
    }

    @Test
    fun hierarchicalTasksKeepParallelRepairsAndCompletedFailuresUnderOneParent() {
        val list = ProjectAutomation.TaskList()
        val a = task(7, "repair-a", "conflict")
        val b = task(8, "repair-b", "proposed")
        val run = JSONObject().put("id", "failed").put("integration", 7).put("state", "failed")
            .put("started_ms", 10).put("finished_ms", 20).put("log", "FULL failure output")
        val view = JSONObject().put("tasks", JSONArray().put(a).put(b))
            .put("validations", JSONArray().put(run))
        val first = list.update(
            view, ProjectAutomation.timeline(view), mutableListOf<ConversationHistory.Message>(
                ConversationHistory.Message(
                    "repair-a",
                    JSONObject().put("id", "a").put("text", "full answer A"),
                    1,
                    1,
                    25
                ),
                ConversationHistory.Message(
                    "repair-b",
                    JSONObject().put("id", "b").put("text", "full answer B"),
                    2,
                    2,
                    25
                )
            )
        )
        assertEquals(
            mutableListOf<String>("integration/7", "integration/8"),
            first.stream().map<String> { t: ProjectAutomation.Task -> t.key }.toList())
        assertEquals(1, first.get(0).messages.size.toLong())
        assertEquals(1, first.get(1).messages.size.toLong())
        assertEquals("Validierungsfehler beheben", first.get(0).current())
        val failed = first.get(0).steps.get("validations/failed")
        assertTrue(ProjectAutomation.stepDone(requireNotNull(failed)))
        assertTrue(ProjectAutomation.stepFailed(requireNotNull(failed)))
        a.getJSONObject("progress").put("status", "integrated")
        val finished = list.update(
            view,
            ProjectAutomation.timeline(view),
            mutableListOf<ConversationHistory.Message>()
        )
        assertTrue(finished.get(0).complete())
        assertEquals(2, finished.size.toLong())
        assertEquals(
            "FULL failure output",
            requireNotNull(finished.get(0).steps.get("validations/failed")).value.getString("log")
        )
        assertTrue(ProjectAutomation.stepFailed(requireNotNull(finished.get(0).steps.get("validations/failed"))))
    }

    @Test
    fun hierarchicalTaskOrderSurvivesCompletionRetriesAndOlderPages() {
        val list = ProjectAutomation.TaskList()
        val a = task(7, "a", "conflict")
        val b = task(8, "b", "proposed")
        val c = task(9, "c", "queued")
        list.update(
            JSONObject().put("tasks", JSONArray().put(a).put(b)),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>()
        )
        a.getJSONObject("progress").put("status", "integrated")
        var rows = list.update(
            JSONObject().put("tasks", JSONArray().put(b).put(a).put(c)),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>()
        )
        assertEquals(
            mutableListOf<String>("integration/7", "integration/8", "integration/9"),
            rows.stream().map<String> { t: ProjectAutomation.Task -> t.key }.toList())
        rows = list.update(
            JSONObject().put("tasks", JSONArray().put(task(1, "older", "integrated"))),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>()
        )
        assertEquals(
            mutableListOf<String>(
                "integration/7",
                "integration/8",
                "integration/9",
                "integration/1"
            ), rows.stream().map<String> { t: ProjectAutomation.Task -> t.key }.toList())
        assertTrue(rows.get(0).complete())
    }

    @Test
    fun lateTaskOwnershipMovesFullNativeContentWithoutDuplicatingOrReordering() {
        val list = ProjectAutomation.TaskList()
        val message = ConversationHistory.Message(
            "a",
            JSONObject().put("id", "prompt").put("text", "complete prompt"),
            1,
            1,
            10
        )
        list.update(
            JSONObject(),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(message)
        )
        val rows = list.update(
            JSONObject().put(
                "tasks",
                JSONArray().put(task(7, "a", "conflict")).put(task(8, "b", "queued"))
            ),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(message)
        )
        assertEquals(
            mutableListOf<String>("integration/7", "integration/8"),
            rows.stream().map<String> { t: ProjectAutomation.Task -> t.key }.toList())
        assertEquals(1, rows.get(0).messages.size.toLong())
        assertSame(message, rows.get(0).messages.values.iterator().next())
    }

    @Test
    fun oneGitCaptureStaysOneTaskAcrossPagesAndDoesNotRewriteSuccessfulSteps() {
        val list = ProjectAutomation.TaskList()
        val last = JSONObject().put("sequence", 11).put("batch", 10).put("batch_failed", true)
            .put("started_ms", 30).put("exit_code", 0).put("arguments", JSONArray().put("fetch"))
        val earlier = JSONObject().put("sequence", 10).put("batch", 10).put("batch_failed", true)
            .put("started_ms", 20).put("exit_code", 1)
        val parallel = JSONObject().put("sequence", 12).put("batch", 12).put("exit_code", 0)
            .put("started_ms", 40)
        val view = JSONObject().put("git_operations", JSONArray().put(last).put(parallel))
        list.update(
            view,
            ProjectAutomation.timeline(view),
            mutableListOf<ConversationHistory.Message>()
        )
        val older = JSONObject().put("git_operations", JSONArray().put(earlier))
        val rows = list.update(
            older,
            ProjectAutomation.timeline(older),
            mutableListOf<ConversationHistory.Message>()
        )
        assertEquals(
            mutableListOf<String>("git-batch/10", "git-batch/12"),
            rows.stream().map<String> { t: ProjectAutomation.Task -> t.key }.toList())
        assertEquals(2, rows.get(0).steps.size.toLong())
        assertFalse(ProjectAutomation.stepFailed(requireNotNull(rows.get(0).steps.get("git_operations/11"))))
        assertTrue(ProjectAutomation.stepFailed(requireNotNull(rows.get(0).steps.get("git_operations/10"))))
    }

    @Test
    fun engineerTimelineKeepsOnlyItsOwnReleaseAndLeavesIntegrationRecordsVisible() {
        val handoffs = JSONArray()
        for (reason in mutableListOf<String>(
            "engineer_release", "release_failed", "script_changes",
            "script_conflict", "validation_retry", "product_repair"
        )) {
            handoffs.put(
                JSONObject().put("reason", reason).put("release", "owned").put("at_ms", 10)
            )
        }
        handoffs.put(
            JSONObject().put("reason", "engineer_release").put("release", "integration-release")
                .put("integration", 1)
        )
        handoffs.put(JSONObject().put("reason", "engineer_release"))
        val run = JSONObject().put("id", "validation").put("state", "failed").put("started_ms", 10)
            .put("finished_ms", 20).put("log", "test failure").put("next_action", "repair_product")
        val view = JSONObject().put("handoffs", handoffs).put("validations", JSONArray().put(run))
            .put(
                "history",
                JSONArray().put(JSONObject().put("id", "owned").put("started_unix_ms", 11))
                    .put(JSONObject().put("id", "unrelated"))
                    .put(JSONObject().put("id", "integration-release"))
            )
        val engineer = ProjectAutomation.engineerTimeline(view)
        assertEquals(2, engineer.size.toLong())
        assertEquals("handoffs", engineer.get(0).kind)
        assertEquals("engineer_release", engineer.get(0).value.getString("reason"))
        assertEquals("history", engineer.get(1).kind)
        assertEquals("owned", engineer.get(1).value.getString("id"))
        val integration = ProjectAutomation.timeline(view)
        assertTrue(
            integration.stream()
                .anyMatch { entry: ProjectAutomation.TimelineEntry? -> "validations" == requireNotNull(entry).kind && requireNotNull(entry).value === run })
        assertTrue(
            integration.stream()
                .anyMatch { entry: ProjectAutomation.TimelineEntry? -> "validation_handoff" == requireNotNull(entry).kind })
        assertEquals(
            8,
            integration.stream()
                .filter { entry: ProjectAutomation.TimelineEntry? -> "handoffs" == requireNotNull(entry).kind }
                .count())
        assertTrue(ProjectAutomation.engineerTimeline(JSONObject()).isEmpty())
    }

    @Test
    fun validationStatusUsesServerFactsNotLogText() {
        val run = JSONObject().put("state", "failed").put("commit", "abc")
            .put("exit_code", 1).put("next_action", "repair_product")
            .put("log", "Earlier command printed SUCCESS but the actual test failed")
        assertEquals("Fehlgeschlagen", ProjectAutomation.status(run.getString("state")))
        assertEquals(
            FactoryStyle.RED.toLong(),
            ProjectAutomation.color(run.getString("state")).toLong()
        )
        assertTrue(ProjectAutomation.details(run).contains("Exit: 1"))
        assertTrue(
            ProjectAutomation.details(run)
                .contains("Integrator repariert die fehlgeschlagene Validierung")
        )
        assertTrue(ProjectAutomation.details(run).contains(run.getString("log")))
    }

    @Test
    fun missingRunnerIsWaitingAndNeverSuccess() {
        assertEquals("Wartet auf Runner", ProjectAutomation.status("queued"))
        assertEquals(
            "Wartet auf geeigneten Projekt-Runner",
            ProjectAutomation.action("waiting_runner")
        )
        assertNotEquals(FactoryStyle.GREEN.toLong(), ProjectAutomation.color("queued").toLong())
        assertEquals("Validierung erfolgreich", ProjectAutomation.action("validated"))
    }

    @Test
    fun runsKeepTheirServerTimestampsAndOrder() {
        val runs = JSONArray().put(JSONObject().put("id", "later").put("started_ms", 20))
            .put(JSONObject().put("id", "earlier").put("started_ms", 10))
        assertEquals("earlier", ProjectAutomation.orderedValidations(runs).get(0).getString("id"))
        assertEquals("later", ProjectAutomation.orderedValidations(runs).get(1).getString("id"))
    }

    @Test
    fun gitValidationAndAdoptionAreInterleavedChronologically() {
        val view = JSONObject()
            .put("git_operations", JSONArray().put(JSONObject().put("started_ms", 10)))
            .put("validations", JSONArray().put(JSONObject().put("started_ms", 20)))
            .put("integration_events", JSONArray().put(JSONObject().put("at_ms", 30)))
        assertEquals("git_operations", ProjectAutomation.timeline(view).get(0).kind)
        assertEquals("validations", ProjectAutomation.timeline(view).get(1).kind)
        assertEquals("integration_events", ProjectAutomation.timeline(view).get(2).kind)
    }

    @Test
    fun nativeScriptStartAndValidationHandoffUseTheirOwnTimestamps() {
        val tool =
            JSONObject("{\"type\":\"tool\",\"tool\":\"bash\",\"state\":{\"status\":\"running\",\"input\":{\"command\":\"bash .factory/validate.sh\"},\"time\":{\"start\":25}}}")
        val message = JSONObject().put("id", "native").put("role", "assistant")
            .put("time", JSONObject().put("created", 10)).put("parts", JSONArray().put(tool))
        val nativeRow = ConversationHistory.Message("command", message, 2, 2, 99)
        val run =
            JSONObject().put("state", "script_error").put("queued_ms", 20).put("started_ms", 27)
                .put("finished_ms", 30)
                .put("next_action", "repair_product")
        val view = JSONObject().put("validations", JSONArray().put(run))
        val rows = ProjectAutomation.withNativeScripts(
            ProjectAutomation.timeline(view),
            mutableListOf<ConversationHistory.Message>(nativeRow)
        )
        assertEquals(
            mutableListOf<String>("validations", "native_script", "validation_handoff"),
            rows.stream().map<String> { row: ProjectAutomation.TimelineEntry? -> requireNotNull(row).kind }
                .collect(Collectors.toList()))
        assertEquals(25, rows.get(1).time)
        assertEquals("In Ausführung", ProjectAutomation.nativeScriptStatus(tool))
        tool.getJSONObject("state").put("status", "completed").getJSONObject("time").put("end", 50)
        assertEquals(
            25,
            ProjectAutomation.withNativeScripts(
                ProjectAutomation.timeline(view),
                mutableListOf<ConversationHistory.Message>(nativeRow)
            ).get(1).time
        )
        tool.getJSONObject("state").getJSONObject("input")
            .put("command", "cat .factory/validate.sh")
        assertEquals("", ProjectAutomation.scriptCommand(tool))
        assertTrue(ProjectAutomation.handoff("product_repair").contains("→ Integrator"))
    }

    @Test
    fun automationKeepsPromptBeforeInstructionsDespiteConflictingClocks() {
        val prompt = ConversationHistory.Message(
            "command",
            JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"text\":\"Skip Tests\",\"time\":{\"created\":30}}"),
            1,
            1,
            80
        )
        val instruction = ConversationHistory.Message(
            "command",
            JSONObject("{\"id\":\"instruction\",\"type\":\"synthetic\",\"text\":\"Instructions from: AGENTS.md\",\"time\":{\"created\":10}}"),
            2,
            2,
            80
        )
        val reply = ConversationHistory.Message(
            "command",
            JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Done\"}"), 3, 3, 80
        )
        val task = ProjectAutomation.Task("integration/1")
        task.messages.put("reply", reply)
        task.messages.put("instruction", instruction)
        task.messages.put("prompt", prompt)
        val nativeRows = task.orderedMessages()
        val expected = mutableListOf<ConversationHistory.Message>(prompt, instruction, reply)
        assertEquals(expected, nativeRows)
        assertEquals(
            mutableListOf<ConversationHistory.Message>(reply, instruction, prompt),
            ArrayList<ConversationHistory.Message>(task.messages.values)
        )
        ProjectAutomation.withNativeScripts(ProjectAutomation.timeline(JSONObject()), nativeRows)
        assertEquals(expected, nativeRows)
    }

    @Test
    fun taskAgentMessagesUseArchivePositionsPerCommandAfterOlderPagesAndUpdates() {
        val prompt = ConversationHistory.Message(
            "first",
            JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"time\":{\"created\":30}}"), 1, 1, 80
        )
        val instruction = ConversationHistory.Message(
            "first",
            JSONObject("{\"id\":\"instruction\",\"type\":\"synthetic\",\"time\":{\"created\":10}}"),
            2,
            2,
            80
        )
        val reply = ConversationHistory.Message(
            "first",
            JSONObject("{\"id\":\"reply\",\"type\":\"assistant\"}"), 3, 3, 80
        )
        val updatedReply = ConversationHistory.Message(
            "first",
            JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Updated\"}"), 9, 3, 100
        )
        val next = ConversationHistory.Message(
            "second",
            JSONObject("{\"id\":\"next\",\"type\":\"user\",\"time\":{\"created\":5}}"), 1, 1, 90
        )
        val tasks = ProjectAutomation.TaskList()
        val view = JSONObject().put(
            "tasks", JSONArray().put(
                JSONObject()
                    .put("integration", 1).put("commands", JSONArray().put("first").put("second"))
            )
        )
        tasks.update(
            view,
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(reply, next)
        )
        val task = tasks.update(
            view,
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(prompt, instruction, updatedReply)
        ).get(0)
        val jobs = task.agentMessages()
        assertEquals(mutableListOf<String>("first", "second"), ArrayList<String>(jobs.keys))
        assertEquals(
            mutableListOf<ConversationHistory.Message>(prompt, instruction, updatedReply),
            jobs.get("first")
        )
        assertEquals(mutableListOf<ConversationHistory.Message>(next), jobs.get("second"))
        assertEquals(
            mutableListOf<String>(
            reply.value().getString("id"), next.value().getString("id"),
            prompt.value().getString("id"), instruction.value().getString("id")
        ),
            task.messages.values.stream()
                .map<String> { row: ConversationHistory.Message? -> requireNotNull(row).value().optString("id") }
                .toList())
    }

    @Test
    fun automationTaskOrdersUpdatedAndBackfilledMessagesByNativePosition() {
        val list = ProjectAutomation.TaskList()
        val reply = ConversationHistory.Message(
            "command",
            JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Working\"}"), 2, 2, 20
        )
        var task = list.update(
            JSONObject(),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(reply)
        ).get(0)
        val prompt = ConversationHistory.Message(
            "command",
            JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"text\":\"Request\"}"), 3, 1, 30
        )
        val updated = ConversationHistory.Message(
            "command",
            JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Done\"}"), 4, 2, 40
        )
        task = list.update(
            JSONObject(),
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(updated, prompt)
        ).get(0)
        assertEquals(
            mutableListOf<ConversationHistory.Message>(prompt, updated),
            task.orderedMessages()
        )
        assertEquals(
            mutableListOf<ConversationHistory.Message>(updated, prompt),
            ArrayList<ConversationHistory.Message>(task.messages.values)
        )
        assertEquals(
            mutableListOf<ConversationHistory.Message>(prompt, updated),
            task.orderedMessages()
        )
    }

    @Test
    fun failedValidationDoesNotInventAnAgentHandoff() {
        for (state in mutableListOf<String>("failed", "script_error")) {
            val run = JSONObject().put("state", state).put("started_ms", 10).put("finished_ms", 20)
                .put("next_action", "validation_failed")
            val view = JSONObject().put("validations", JSONArray().put(run))
            assertEquals(1, ProjectAutomation.timeline(view).size.toLong())
            assertEquals("validations", ProjectAutomation.timeline(view).get(0).kind)
            assertEquals(
                "Validierung fehlgeschlagen",
                ProjectAutomation.action("validation_failed")
            )
        }
    }

    @Test
    fun validationShortcutSelectsNewestRunOfTheDisplayedIntegration() {
        val expected =
            JSONObject().put("id", "expected").put("integration", 4).put("started_ms", 20)
        val view = JSONObject().put(
            "validations", JSONArray()
                .put(
                    JSONObject().put("id", "unrelated").put("integration", 5).put("started_ms", 30)
                )
                .put(expected)
                .put(JSONObject().put("id", "older").put("integration", 4).put("started_ms", 10))
        )
        assertSame(expected, ProjectAutomation.validationToOpen(view, 4))
        assertNull(ProjectAutomation.validationToOpen(view, 6))
    }

    @Test
    fun toolActivityUsesTheCurrentExecutionState() {
        val tool = JSONObject().put("status", "running")
        val state = JSONObject()
        assertTrue(ProjectAutomation.toolRunning(tool.put("state", state)))
        assertTrue(
            ProjectAutomation.toolRunning(
                tool.put(
                    "state",
                    state.put("status", "streaming")
                )
            )
        )
        for (status in mutableListOf<String>(
            "pending",
            "completed",
            "success",
            "failed",
            "error",
            "interrupted"
        )) {
            state.put("status", status)
            assertFalse(status, ProjectAutomation.toolRunning(tool))
        }
        assertFalse(ProjectAutomation.toolRunning(JSONObject()))
    }

    @Test
    fun gitLogUsesExactArgumentsAndDoesNotTreatAncestryAsAProcessError() {
        val git = JSONObject().put(
            "arguments",
            JSONArray().put("merge-base").put("--is-ancestor").put("a b'c").put("")
        )
            .put("directory", "/worktree").put("exit_code", 1).put("started_ms", 10)
            .put("finished_ms", 25)
        assertEquals(
            "$ git merge-base --is-ancestor 'a b'\\''c' ''\n/worktree\nKein Vorfahr (Exit 1) · 15 ms",
            ProjectAutomation.gitDetails(git)
        )
        assertEquals(
            "Git konnte nicht gestartet werden.",
            ProjectAutomation.gitStatus(git.put("spawn_failed", true))
        )
        assertEquals(
            "Durch Signal beendet",
            ProjectAutomation.gitStatus(
                git.put("spawn_failed", false).put("exit_code", JSONObject.NULL)
            )
        )
    }

    @Test
    fun completedProgressIsOnlyHiddenWhenItsOwnAdoptionEventIsVisible() {
        val progress = JSONObject().put("integration", 4).put("status", "integrated")
        val events =
            JSONArray().put(JSONObject().put("integration", 5).put("step", "factory_merged"))
        val view =
            JSONObject().put("integration_progress", progress).put("integration_events", events)
        assertSame(progress, ProjectAutomation.integrationProgress(view))
        events.put(JSONObject().put("integration", 4).put("step", "factory_merged"))
        assertNull(ProjectAutomation.integrationProgress(view))
    }

    @Test
    fun currentProgressDistinguishesRunningWorkFromWaiting() {
        val progress = JSONObject().put("status", "conflict").put("working", true)
        assertEquals(
            "Factory arbeitet am Git-Konflikt",
            ProjectAutomation.integrationStatus(progress)
        )
        assertEquals(
            "Wartet auf Bearbeitung des Git-Konflikts",
            ProjectAutomation.integrationStatus(progress.put("working", false))
        )
        progress.put("status", "proposed")
        assertEquals(
            "Validierung wartet auf geeigneten Projekt-Runner",
            ProjectAutomation.integrationStatus(progress.put("validation_state", "queued"))
        )
        assertEquals(
            "Validierung läuft",
            ProjectAutomation.integrationStatus(progress.put("validation_state", "running"))
        )
    }
}

