package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.stream.Collectors
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ContractTest : ContractFixture() {
    @Test
    fun reviewedDiagnosisLeavesImplementerWithoutGitPublication() {
        val snapshot =
            JSONObject(
                """
                {"tickets":[{"id":"diagnosis","project_id":"project","status":"waiting_acceptance",
                              "execution_command":"source","state_changed_unix_ms":1000000,"updated_unix_ms":1000000},
                            {"id":"follow-up","project_id":"project","status":"in_progress","execution_command":"next"}],
                 "streams":[{"id":"shared","project_id":"project","ticket_ids":["diagnosis","follow-up"]}],
                 "commands":[{"id":"source","stream_id":"shared","kind":"run_agent","state":"succeeded",
                               "agent_spec":{},"workspace_spec":{"setup":{"repository_source":"/repo"}},
                               "result":{"agent":{"phase":"succeeded","summary":"[yoloforge:publication-prepared]"}}},
                             {"id":"next","stream_id":"shared","kind":"run_agent","state":"accepted",
                              "agent_spec":{"continuation":{"root_command_id":"source","previous_command_id":"source"}},
                              "agent_progress":{"phase":"running"}}],"questions":[]}
                
                """
                    .trimIndent()
            )
        val flow = IntentFlow(snapshot)
        val diagnosis = requireNotNull(flow.find("tickets", "diagnosis"))
        assertEquals(IntentFlow.CURRENT.toLong(), flow.bucket(diagnosis).toLong())
        assertEquals("Warten auf Abnahme", flow.status(diagnosis))
        assertEquals(IntentFlow.RESULT.toLong(), flow.stage(diagnosis).toLong())
        assertEquals(
            IntentFlow.EXECUTION.toLong(),
            flow.stage(flow.find("tickets", "follow-up")).toLong(),
        )

        diagnosis.put("status", "in_progress")
        assertEquals(IntentFlow.CURRENT.toLong(), flow.bucket(diagnosis).toLong())
        assertEquals(IntentFlow.EXECUTION.toLong(), flow.stage(diagnosis).toLong())
        diagnosis.put("status", "accepted")
        val questions = snapshot.getJSONArray("questions")
        questions.put(JSONObject("{\"command_id\":\"source\",\"state\":\"pending\"}"))
        assertEquals(IntentFlow.ARCHIVE.toLong(), flow.bucket(diagnosis).toLong())
        questions.remove(0)
        val result =
            requireNotNull(flow.command(diagnosis)).getJSONObject("result").getJSONObject("agent")
        result.put("summary", "[yoloforge:publication-blocked]")
        assertEquals(IntentFlow.ARCHIVE.toLong(), flow.bucket(diagnosis).toLong())
        assertEquals(-1, flow.stage(diagnosis).toLong())
    }

    @Test
    fun completedDiscussionAwaitsHandoffRatherThanAReply() {
        val ticket =
            JSONObject(
                """
                {"status":"discussion_running","routing_note":"Diskussion offen","execution_command":"turn"}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject(
                """
                {"commands":[{"id":"turn","kind":"run_agent","state":"accepted",
                    "agent_spec":{"discussion":true,"read_only":true},"agent_progress":{"phase":"waiting_input"}}],
                 "questions":[{"command_id":"old-turn","state":"pending"}],"tickets":[]}
                
                """
                    .trimIndent()
            )
        val flow = IntentFlow(snapshot)
        val turn = requireNotNull(flow.command(ticket))
        val questions = snapshot.getJSONArray("questions")
        snapshot.getJSONArray("tickets").put(ticket)
        val input = IntentState.DiscussionNeedsReply.label(true)
        val running = IntentState.DiscussionRunning.label(true)

        assertEquals("", IntentFlow.visibleRoutingNote(ticket))
        assertEquals(running, flow.status(ticket)) // WaitingInput alone is not an Inbox question.
        val question = JSONObject("{\"command_id\":\"turn\",\"state\":\"pending\"}")
        questions.put(question)
        ticket.put("status", "discussion_needs_reply")
        assertEquals(input, flow.status(ticket))
        assertEquals(IntentFlow.color("Braucht Antwort").toLong(), IntentFlow.color(input).toLong())
        question.put("orchestration_note", "automation pending")
        ticket.put("status", "discussion_running")
        assertEquals(running, flow.status(ticket))
        question.remove("orchestration_note")
        question.put("state", "rejected")
        ticket.put("status", "discussion_needs_reply")
        assertEquals(input, flow.status(ticket))
        assertNotNull(flow.discussionQuestionBlocker(turn))
        question.put("state", "answer_queued")
        ticket.put("status", "discussion_running")
        assertEquals(running, flow.status(ticket))
        assertNotNull(flow.discussionQuestionBlocker(turn))
        question.put("state", "unknown")
        ticket.put("status", "discussion_waiting_runner")
        assertEquals(IntentState.DiscussionWaitingRunner.label(true), flow.status(ticket))
        assertNotNull(flow.discussionQuestionBlocker(turn))
        questions.remove(1)
        turn.getJSONObject("agent_progress").put("phase", "running")
        ticket.put("status", "discussion_running")
        assertEquals(running, flow.status(ticket))
        questions.put(question)
        turn.put("state", "succeeded")
        turn.getJSONObject("agent_progress").put("phase", "succeeded")
        ticket.put("status", "discussion_needs_decision")
        assertEquals(IntentState.DiscussionNeedsDecision.label(true), flow.status(ticket))
        assertNull(flow.discussionQuestionBlocker(turn))
        question.put("state", "pending")
        assertNotNull(flow.discussionQuestionBlocker(turn))
        questions.remove(1)
        assertEquals(
            IntentState.DiscussionNeedsDecision.label(true),
            flow.conversationStatus(turn, null),
        )
        assertEquals(0, flow.attention(ticket).toLong())
        assertEquals(
            "Fertig",
            flow.conversationStatus(
                JSONObject("{\"id\":\"other\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}"),
                null,
            ),
        )
        snapshot.put(
            "session_closures",
            JSONArray().put(JSONObject().put("root_command_id", "turn")),
        )
        assertEquals(
            IntentState.DiscussionNeedsDecision.label(true),
            flow.conversationStatus(turn, ticket),
        )
        snapshot.remove("session_closures")
        assertEquals(IntentFlow.CURRENT.toLong(), flow.bucket(ticket).toLong())
        turn.put("state", "pending")
        turn.remove("agent_progress")
        ticket.put("status", "discussion_queued")
        assertEquals(IntentState.DiscussionQueued.label(true), flow.status(ticket))
        ticket.remove("execution_command")
        ticket.put("status", "backlog")
        assertEquals("Eingereiht", flow.status(ticket))
    }

    @Test
    fun implementationWaitsForANewEnoughTicketAndStartedAgent() {
        val ticket =
            JSONObject(
                "{\"id\":\"t\",\"status\":\"discussion_needs_decision\",\"revision\":4,\"execution_command\":\"discussion\",\"routing_note\":\"Diskussion offen\"}"
            )
        val snapshot =
            JSONObject(
                """
                {"commands":[{"id":"discussion","kind":"run_agent","state":"succeeded","agent_spec":{"discussion":true}},
                  {"id":"prep","kind":"prepare_workspace","state":"accepted"},
                  {"id":"queued","kind":"run_agent","state":"pending"},
                  {"id":"work","kind":"run_agent","state":"accepted"}]}
                
                """
                    .trimIndent()
            )
        val flow = IntentFlow(snapshot)
        assertNull(flow.implementationAfter(ticket, 5))
        ticket.put("revision", 5).remove("routing_note")
        assertNull(flow.implementationAfter(ticket, 5))
        ticket.put("status", "implementation_queued")
        assertNull(flow.implementationAfter(ticket.put("execution_command", "prep"), 5))
        assertNull(flow.implementationAfter(ticket.put("execution_command", "queued"), 5))
        assertEquals(
            "work",
            requireNotNull(flow.implementationAfter(ticket.put("execution_command", "work"), 5))
                .getString("id"),
        )
    }

    @Test
    fun foregroundFeedDeduplicatesAndSignalsReconnect() {
        val path = "GET /v1/desktop/events/stream"
        DelayedFactory().use { factory ->
            factory
                .hold(
                    path,
                    200,
                    ": heartbeat\n\nid: 5\ndata: {\"sequence\":5}\n\ndata: {\"sequence\":6}\n\n",
                )
                .use { first ->
                    val invalidations = CountDownLatch(2)
                    val total = AtomicInteger()
                    factory.reply(path, 200, ": heartbeat\n\ndata: {\"sequence\":6}\n\n")
                    SnapshotEvents(
                            Api(factory.endpoint(), "test"),
                            5,
                            {
                                total.incrementAndGet()
                                invalidations.countDown()
                            },
                        )
                        .use { feed ->
                            first.await()
                            first.close()
                            assertTrue(invalidations.await(5, TimeUnit.SECONDS))
                            assertEquals(6, feed.cursor())
                            assertEquals(
                                "One new event and one reconnect, without replay",
                                2,
                                total.get().toLong(),
                            )
                        }
                }
        }
    }

    @Test
    fun implementationTurnsShareAnUnnumberedEntry() {
        val ticket =
            JSONObject(
                "{\"id\":\"intent\",\"project_id\":\"project\",\"execution_command\":\"implementation-turn\"}"
            )
        val snapshot =
            JSONObject(
                """
                {"streams":[{"id":"discussion-stream","project_id":"project","ticket_ids":["intent"]},
                            {"id":"work-stream","project_id":"project","ticket_ids":["intent"]}],
                 "commands":[
                    {"id":"discussion","stream_id":"discussion-stream","kind":"run_agent","created_unix_ms":1,"agent_spec":{"discussion":true,"read_only":true}},
                    {"id":"discussion-reply","stream_id":"discussion-stream","kind":"run_agent","created_unix_ms":2,"agent_spec":{"discussion":true,"continuation":{"root_command_id":"discussion"}}},
                    {"id":"implementation","stream_id":"work-stream","kind":"run_agent","created_unix_ms":3},
                    {"id":"implementation-turn","stream_id":"work-stream","kind":"run_agent","created_unix_ms":4,"agent_spec":{"continuation":{"root_command_id":"implementation"}}}
                 ]}
                
                """
                    .trimIndent()
            )
        val flow = IntentFlow(snapshot)
        var choices = flow.runChoices(ticket)
        assertEquals(
            mutableListOf<String>("Diskussion", "Implementierung"),
            choices.stream().map { choice -> choice.label }.collect(Collectors.toList()),
        )
        assertEquals("discussion-reply", choices.get(0).run.getString("id"))
        assertEquals("implementation-turn", choices.get(1).run.getString("id"))
        assertTrue(choices.get(0).matches(flow.find("commands", "discussion")))
        assertTrue(choices.get(1).matches(flow.find("commands", "implementation")))
        assertFalse(choices.get(1).matches(flow.find("commands", "discussion-reply")))

        snapshot
            .getJSONArray("commands")
            .put(
                JSONObject(
                    """
                    {"id":"retry","stream_id":"work-stream","kind":"run_agent","created_unix_ms":5,"agent_spec":{"discussion":false}}
                    
                    """
                        .trimIndent()
                )
            )
        ticket.put("execution_command", "retry")
        choices = IntentFlow(snapshot).runChoices(ticket)
        assertEquals(
            mutableListOf<String>("Diskussion", "Implementierung", "Implementierung"),
            choices.stream().map { choice -> choice.label }.collect(Collectors.toList()),
        )
    }

    @Test
    fun reviewTurnsShareAnUnnumberedEntryAcrossSnapshots() {
        val snapshot =
            JSONObject(
                """
                {"commands":[
                    {"id":"first","kind":"run_agent","created_unix_ms":1,"agent_spec":{"role":"reviewer","review_of":"intent","review_source":"work-1"}},
                    {"id":"other","kind":"run_agent","created_unix_ms":2,"agent_spec":{"role":"reviewer","review_of":"other-intent"}},
                    {"id":"second","kind":"run_agent","created_unix_ms":3,"agent_spec":{"role":"reviewer","review_of":"intent","review_source":"work-2","continuation":{"root_command_id":"first"}}}
                ]}
                
                """
                    .trimIndent()
            )
        val flow = IntentFlow(snapshot)
        val choices = flow.runChoices(JSONObject("{\"id\":\"intent\"}"))
        assertEquals(1, choices.size.toLong())
        assertEquals("Reviewer", choices.get(0).label)
        assertEquals("second", choices.get(0).run.getString("id"))
        assertTrue(choices.get(0).matches(flow.find("commands", "first")))
    }

    @Test
    fun gitMergeDoesNotCountAsAMergerAttempt() {
        val ticket =
            JSONObject(
                "{\"id\":\"intent\",\"project_id\":\"project\",\"execution_command\":\"agent-2\"}"
            )
        val snapshot =
            JSONObject(
                """
                {"streams":[{"id":"work","project_id":"project","ticket_ids":["intent"]}],
                 "commands":[
                    {"id":"git","stream_id":"work","kind":"run_agent","created_unix_ms":1,"agent_spec":{"role":"merger","prompt":"factory_direct_merge=95a463dc-1dc4-4924-a43b-9136e645cfa0"}},
                    {"id":"agent-1","stream_id":"work","kind":"run_agent","created_unix_ms":2,"agent_spec":{"role":"merger","prompt":"factory_merge_parent=git"}},
                    {"id":"agent-2","stream_id":"work","kind":"run_agent","created_unix_ms":3,"agent_spec":{"role":"merger","prompt":"factory_merge_parent=git"}}
                 ]}
                
                """
                    .trimIndent()
            )
        val choices = IntentFlow(snapshot).runChoices(ticket)
        assertEquals(
            mutableListOf<String>("Git Merge", "Integrator Versuch 1", "Integrator Versuch 2"),
            choices.stream().map { choice -> choice.label }.collect(Collectors.toList()),
        )
        assertEquals("Integrator Versuch 1", choices.get(1).selectedLabel())
    }
}
