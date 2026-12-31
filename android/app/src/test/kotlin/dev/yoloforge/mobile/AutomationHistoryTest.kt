package dev.yoloforge.mobile

import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class AutomationHistoryTest {
    @Test
    fun taskAgentMessagesUseArchivePositionsPerCommandAfterOlderPagesAndUpdates() {
        val prompt =
            ConversationHistory.Message(
                "first",
                JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"time\":{\"created\":30}}"),
                1,
                1,
                80,
            )
        val instruction =
            ConversationHistory.Message(
                "first",
                JSONObject(
                    "{\"id\":\"instruction\",\"type\":\"synthetic\",\"time\":{\"created\":10}}"
                ),
                2,
                2,
                80,
            )
        val reply =
            ConversationHistory.Message(
                "first",
                JSONObject("{\"id\":\"reply\",\"type\":\"assistant\"}"),
                3,
                3,
                80,
            )
        val updatedReply =
            ConversationHistory.Message(
                "first",
                JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Updated\"}"),
                9,
                3,
                100,
            )
        val next =
            ConversationHistory.Message(
                "second",
                JSONObject("{\"id\":\"next\",\"type\":\"user\",\"time\":{\"created\":5}}"),
                1,
                1,
                90,
            )
        val tasks = ProjectAutomation.TaskList()
        val view =
            JSONObject()
                .put(
                    "tasks",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("integration", 1)
                                .put("commands", JSONArray().put("first").put("second"))
                        ),
                )
        tasks.update(
            view,
            mutableListOf<ProjectAutomation.TimelineEntry>(),
            mutableListOf<ConversationHistory.Message>(reply, next),
        )
        val task =
            tasks
                .update(
                    view,
                    mutableListOf<ProjectAutomation.TimelineEntry>(),
                    mutableListOf<ConversationHistory.Message>(prompt, instruction, updatedReply),
                )
                .get(0)
        val jobs = task.agentMessages()
        assertEquals(mutableListOf<String>("first", "second"), ArrayList<String>(jobs.keys))
        assertEquals(
            mutableListOf<ConversationHistory.Message>(prompt, instruction, updatedReply),
            jobs.get("first"),
        )
        assertEquals(mutableListOf<ConversationHistory.Message>(next), jobs.get("second"))
        assertEquals(
            mutableListOf<String>(
                reply.value.getString("id"),
                next.value.getString("id"),
                prompt.value.getString("id"),
                instruction.value.getString("id"),
            ),
            task.messages.values
                .stream()
                .map<String> { row: ConversationHistory.Message? ->
                    requireNotNull(row).value.optString("id")
                }
                .toList(),
        )
    }

    @Test
    fun automationTaskOrdersUpdatedAndBackfilledMessagesByNativePosition() {
        val list = ProjectAutomation.TaskList()
        val reply =
            ConversationHistory.Message(
                "command",
                JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Working\"}"),
                2,
                2,
                20,
            )
        var task =
            list
                .update(
                    JSONObject(),
                    mutableListOf<ProjectAutomation.TimelineEntry>(),
                    mutableListOf<ConversationHistory.Message>(reply),
                )
                .get(0)
        val prompt =
            ConversationHistory.Message(
                "command",
                JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"text\":\"Request\"}"),
                3,
                1,
                30,
            )
        val updated =
            ConversationHistory.Message(
                "command",
                JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Done\"}"),
                4,
                2,
                40,
            )
        task =
            list
                .update(
                    JSONObject(),
                    mutableListOf<ProjectAutomation.TimelineEntry>(),
                    mutableListOf<ConversationHistory.Message>(updated, prompt),
                )
                .get(0)
        assertEquals(
            mutableListOf<ConversationHistory.Message>(prompt, updated),
            task.orderedMessages(),
        )
        assertEquals(
            mutableListOf<ConversationHistory.Message>(updated, prompt),
            ArrayList<ConversationHistory.Message>(task.messages.values),
        )
        assertEquals(
            mutableListOf<ConversationHistory.Message>(prompt, updated),
            task.orderedMessages(),
        )
    }

    @Test
    fun failedValidationDoesNotInventAnAgentHandoff() {
        for (state in mutableListOf<String>("failed", "script_error")) {
            val run =
                JSONObject()
                    .put("state", state)
                    .put("started_ms", 10)
                    .put("finished_ms", 20)
                    .put("next_action", "validation_failed")
            val view = JSONObject().put("validations", JSONArray().put(run))
            assertEquals(1, ProjectAutomation.timeline(view).size.toLong())
            assertEquals("validations", ProjectAutomation.timeline(view).get(0).kind)
            assertEquals(
                "Validierung fehlgeschlagen",
                ProjectAutomation.action("validation_failed"),
            )
        }
    }

    @Test
    fun validationShortcutSelectsNewestRunOfTheDisplayedIntegration() {
        val expected =
            JSONObject().put("id", "expected").put("integration", 4).put("started_ms", 20)
        val view =
            JSONObject()
                .put(
                    "validations",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", "unrelated")
                                .put("integration", 5)
                                .put("started_ms", 30)
                        )
                        .put(expected)
                        .put(
                            JSONObject()
                                .put("id", "older")
                                .put("integration", 4)
                                .put("started_ms", 10)
                        ),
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
            ProjectAutomation.toolRunning(tool.put("state", state.put("status", "streaming")))
        )
        for (status in
            mutableListOf<String>(
                "pending",
                "completed",
                "success",
                "failed",
                "error",
                "interrupted",
            )) {
            state.put("status", status)
            assertFalse(status, ProjectAutomation.toolRunning(tool))
        }
        assertFalse(ProjectAutomation.toolRunning(JSONObject()))
    }

    @Test
    fun gitLogUsesExactArgumentsAndDoesNotTreatAncestryAsAProcessError() {
        val git =
            JSONObject()
                .put(
                    "arguments",
                    JSONArray().put("merge-base").put("--is-ancestor").put("a b'c").put(""),
                )
                .put("directory", "/worktree")
                .put("exit_code", 1)
                .put("started_ms", 10)
                .put("finished_ms", 25)
        assertEquals(
            "$ git merge-base --is-ancestor 'a b'\\''c' ''\n/worktree\nKein Vorfahr (Exit 1) · 15 ms",
            IntegrationPresentation.gitDetails(git),
        )
        assertEquals(
            "Git konnte nicht gestartet werden.",
            IntegrationPresentation.gitStatus(git.put("spawn_failed", true)),
        )
        assertEquals(
            "Durch Signal beendet",
            IntegrationPresentation.gitStatus(
                git.put("spawn_failed", false).put("exit_code", JSONObject.NULL)
            ),
        )
    }

    @Test
    fun completedProgressIsOnlyHiddenWhenItsOwnAdoptionEventIsVisible() {
        val progress = JSONObject().put("integration", 4).put("status", "integrated")
        val events =
            JSONArray().put(JSONObject().put("integration", 5).put("step", "factory_merged"))
        val view =
            JSONObject().put("integration_progress", progress).put("integration_events", events)
        assertSame(progress, IntegrationPresentation.integrationProgress(view))
        events.put(JSONObject().put("integration", 4).put("step", "factory_merged"))
        assertNull(IntegrationPresentation.integrationProgress(view))
    }

    @Test
    fun currentProgressDistinguishesRunningWorkFromWaiting() {
        val progress = JSONObject().put("status", "conflict").put("working", true)
        assertEquals(
            "Factory arbeitet am Git-Konflikt",
            IntegrationPresentation.integrationStatus(progress),
        )
        assertEquals(
            "Wartet auf Bearbeitung des Git-Konflikts",
            IntegrationPresentation.integrationStatus(progress.put("working", false)),
        )
        progress.put("status", "proposed")
        assertEquals(
            "Merge-Ergebnis liegt der Factory zur Übernahme vor",
            IntegrationPresentation.integrationStatus(progress),
        )
        assertEquals(
            "Validierung wartet auf geeigneten Projekt-Runner",
            IntegrationPresentation.integrationStatus(progress.put("validation_state", "queued")),
        )
        assertEquals(
            "Validierung läuft",
            IntegrationPresentation.integrationStatus(progress.put("validation_state", "running")),
        )
    }
}
