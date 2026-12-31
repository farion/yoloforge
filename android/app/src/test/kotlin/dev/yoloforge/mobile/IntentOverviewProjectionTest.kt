package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentOverviewProjectionTest {
    @Test
    fun acceptanceNeverExposesOverviewActivityButKeepsTheSession() {
        val run =
            JSONObject()
                .put("id", "run")
                .put("kind", "run_agent")
                .put("state", "accepted")
                .put("agent_spec", JSONObject().put("role", "implementer"))
        val ticket = JSONObject().put("execution_command", "run").put("status", "in_progress")
        val flow = IntentFlow(JSONObject().put("commands", JSONArray().put(run)))
        assertSame(run, flow.overviewActivityRun(ticket))
        for (status in mutableListOf<String>("waiting_acceptance", "target_main_confirmed")) {
            ticket.put("status", status)
            assertSame(run, flow.currentRun(ticket))
            assertNull(flow.overviewActivityRun(ticket))
        }
    }

    @Test
    fun intentMenuCountsOnlyProjectDraftsAndDoesNotCountAPagedSnapshot() {
        val tickets =
            JSONArray()
                .put(JSONObject().put("project_id", "demo").put("status", "draft"))
                .put(JSONObject().put("project_id", "demo").put("status", "backlog"))
                .put(JSONObject().put("project_id", "other").put("status", "draft"))
        val snapshot = JSONObject().put("tickets", tickets)
        assertEquals(1, IntentFlow(snapshot).intentMenuDraftCount("demo", true, null).toLong())
        snapshot.put("server_capabilities", JSONArray().put("indexed-desktop-reads-v1"))
        val flow = IntentFlow(snapshot)
        val navigation = JSONObject().put("project_id", "demo").put("intents", 15).put("drafts", 6)
        assertEquals(6, flow.intentMenuDraftCount("demo", true, navigation).toLong())
        assertEquals(0, flow.intentMenuDraftCount("other", true, navigation).toLong())
        assertEquals(0, flow.intentMenuDraftCount("demo", true, null).toLong())
        assertEquals(0, flow.intentMenuDraftCount("demo", false, navigation).toLong())
        assertEquals(
            0,
            flow.intentMenuDraftCount("demo", true, navigation.put("drafts", 0)).toLong(),
        )
    }

    @Test
    fun overviewActiveLanesMatchDesktopActivityGroups() {
        val states =
            arrayOf<Array<IntentState?>>(
                arrayOf<IntentState?>(
                    IntentState.RecoveryNeedsReply,
                    IntentState.DispatchBlocked,
                    IntentState.ReworkQueued,
                ),
                arrayOf<IntentState?>(
                    IntentState.ImplementationNeedsReply,
                    IntentState.ExecutionModelMissing,
                    IntentState.InProgress,
                ),
                arrayOf<IntentState?>(
                    IntentState.ValidationNeedsReply,
                    IntentState.ValidationBlocked,
                    IntentState.Validating,
                ),
            )
        for (stage in IntentFlow.ROUTING..IntentFlow.VALIDATION) {
            val commands = JSONArray()
            val reply =
                JSONObject().put("id", "reply").put("status", requireNotNull(states[stage][0]).code)
            val failure =
                JSONObject()
                    .put("id", "failure")
                    .put("status", requireNotNull(states[stage][1]).code)
                    .put("priority", 255)
            val activity = ArrayList<JSONObject>()
            for (phase in
                mutableListOf<String>(
                    "running",
                    "starting",
                    "finalizing",
                    "waiting_input",
                    "unknown",
                )) {
                val id = "run-" + phase
                commands.put(
                    JSONObject()
                        .put("id", id)
                        .put("kind", "run_agent")
                        .put("state", "accepted")
                        .put(
                            "agent_spec",
                            JSONObject()
                                .put(
                                    "role",
                                    if (stage == IntentFlow.VALIDATION) "reviewer"
                                    else "implementer",
                                ),
                        )
                        .put("agent_progress", JSONObject().put("phase", phase))
                )
                activity.add(
                    JSONObject()
                        .put("id", id)
                        .put("status", requireNotNull(states[stage][2]).code)
                        .put("execution_command", id)
                        .put("created_unix_ms", activity.size)
                )
            }
            val idle =
                JSONObject().put("id", "idle").put("status", requireNotNull(states[stage][2]).code)
            val lane =
                ArrayList<JSONObject>(
                    mutableListOf<JSONObject>(
                        idle,
                        failure,
                        activity.get(4),
                        activity.get(3),
                        activity.get(2),
                        activity.get(1),
                        activity.get(0),
                        reply,
                    )
                )
            val flow = IntentFlow(JSONObject().put("commands", commands))
            flow.sortOverviewLane(stage, lane)
            // Running (including resumed waiting_input) precedes failures; accepted
            // but non-running commands follow failures, ahead of queued work.
            assertEquals(
                "stage " + stage,
                mutableListOf<JSONObject>(
                    reply,
                    activity.get(0),
                    activity.get(1),
                    activity.get(2),
                    activity.get(3),
                    failure,
                    activity.get(4),
                    idle,
                ),
                lane,
            )
        }
    }

    @Test
    fun overviewAcceptanceKeepsOrderWhenTheServerPageRefills() {
        val flow = IntentFlow(JSONObject())
        val first =
            JSONObject()
                .put("id", "b")
                .put("status", "waiting_acceptance")
                .put("created_unix_ms", 20)
        val second =
            JSONObject()
                .put("id", "a")
                .put("status", "waiting_acceptance")
                .put("created_unix_ms", 20)
        val older =
            JSONObject()
                .put("id", "c")
                .put("status", "waiting_acceptance")
                .put("created_unix_ms", 10)
                .put("priority", 255)
        val lane = ArrayList<JSONObject>(mutableListOf<JSONObject>(second, first))
        flow.sortOverviewLane(IntentFlow.RESULT, lane)
        assertEquals(mutableListOf<JSONObject>(first, second), lane)

        lane.remove(first)
        lane.add(0, older)
        flow.sortOverviewLane(IntentFlow.RESULT, lane)
        assertEquals(mutableListOf<JSONObject>(second, older), lane)
    }

    @Test
    fun intentListPreviewDropsOnlyBlankLines() {
        assertEquals(
            "Erste Zeile\n  Zweite Zeile\nDritte Zeile",
            IntentFlow.listPreview(
                "\r\nErste Zeile\r\n \t\r\n  Zweite Zeile\n\u00a0\nDritte Zeile\n"
            ),
        )
        assertEquals("", IntentFlow.listPreview("\n \t\r\n"))
    }

    @Test
    fun everyCanonicalStateControlsLabelsActionsBucketsAndOverview() {
        val flow = IntentFlow(JSONObject())
        for (state in IntentState.values()) {
            val ticket =
                JSONObject()
                    .put("status", state.code)
                    .put("state_changed_unix_ms", 1000000)
                    .put("updated_unix_ms", 1000000)
            assertEquals(state.label(true), flow.status(ticket))
            assertEquals(state.label(false), IntentFlow.state(ticket).label(false))
            val column =
                when (state.column) {
                    "Orchestrator" -> IntentFlow.ROUTING
                    "Implementer" -> IntentFlow.EXECUTION
                    "Validation" -> IntentFlow.VALIDATION
                    "Completed" -> if (state.permits("accept")) IntentFlow.RESULT else -1
                    else -> -1
                }
            assertEquals(state.code, column.toLong(), flow.stage(ticket).toLong())
            val bucket =
                if (state == IntentState.Draft) IntentFlow.DRAFT
                else if (state.permits("accept")) IntentFlow.CURRENT
                else
                    (if ("done" == state.lifecycle || "cancelled" == state.lifecycle)
                        IntentFlow.ARCHIVE
                    else IntentFlow.CURRENT)
            assertEquals(state.code, bucket.toLong(), flow.bucket(ticket).toLong())
            for (action in
                arrayOf<String>(
                    "edit",
                    "enqueue",
                    "reopen",
                    "retry",
                    "implement",
                    "close",
                    "answer",
                    "prompt",
                    "cancel",
                    "handoff",
                    "validate",
                    "approve",
                    "reconcile",
                )) assertEquals(
                state.code + "/" + action,
                state.permits(action),
                IntentFlow.permits(ticket, action),
            )
            assertEquals(
                state.code,
                state.permits("enqueue") || state.permits("reopen") || state.permits("retry"),
                IntentAction.Requeue.permittedBy(state),
            )
            assertEquals(
                state.code,
                state.permits("implement") || state.permits("retry") || state.permits("reopen"),
                IntentAction.Implement.permittedBy(state),
            )
            assertEquals(
                state.code,
                state.permits("validate"),
                IntentAction.Validate.permittedBy(state),
            )
            assertEquals(
                state.code,
                state.permits("approve"),
                IntentAction.Merge.permittedBy(state),
            )
            assertEquals(
                state.code,
                state.permits("accept"),
                IntentAction.Accept.permittedBy(state),
            )
            for (action in listOf(IntentAction.Archive, IntentAction.Unarchive)) {
                assertEquals(state.code, bucket == IntentFlow.ARCHIVE, action.permittedBy(state))
            }
            if (bucket == IntentFlow.ARCHIVE) {
                ticket.put("keep_active", true)
                assertEquals(IntentFlow.CURRENT, flow.bucket(ticket))
                assertEquals(state, IntentFlow.state(ticket))
                ticket.remove("keep_active")
            }
            // Explanations, stale legacy flags and command phases never override the server fact.
            ticket.put("draft", state != IntentState.Draft).put("routing_note", "Diskussion offen")
            assertEquals(state.label(true), flow.status(ticket))
            assertEquals(bucket.toLong(), flow.bucket(ticket).toLong())
            assertEquals(column.toLong(), flow.stage(ticket).toLong())
            ticket.put(
                "routing_note",
                "Merge blockiert: Zielbranch ist mit überlappenden lokalen Änderungen ausgecheckt.",
            )
            assertEquals(state.label(true), flow.status(ticket))
        }
    }

    @Test
    fun projectChooserPlaceholderHasNoOverviewAttention() {
        val snapshot = JSONObject()
        val response = JSONObject().put("snapshot", snapshot)
        val flow = ApiView(response, JSONObject()).flow()
        assertNull(flow.overviewAttention(null))
        assertNull(flow.overviewAttention(""))
        assertNull(flow.overviewAttention("demo"))
        response.put("navigation", JSONObject().put("overview_waiting_acceptance", true))
        assertNull(flow.overviewAttention(""))
        assertNull(flow.overviewAttention("demo"))
    }

    @Test
    fun overviewWorkAndWaitingTakePriorityOverAcceptanceButNotQuestions() {
        val ticket = JSONObject().put("status", "waiting_runner").put("project_id", "demo")
        val other = JSONObject().put("status", "waiting_runner").put("project_id", "demo")
        val blockedElsewhere =
            JSONObject().put("status", "handoff_blocked").put("project_id", "elsewhere")
        val snapshot =
            JSONObject().put("tickets", JSONArray().put(ticket).put(other).put(blockedElsewhere))
        val response =
            JSONObject().put("snapshot", snapshot).put("rows", snapshot.getJSONArray("tickets"))
        val flow = ApiView(response, JSONObject()).flow()
        assertNull(flow.overviewAttention(null))
        assertEquals(
            R.drawable.ic_clock.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        assertEquals(AMBER.toLong(), requireNotNull(flow.overviewAttention("demo")).color.toLong())
        ticket.put("status", "waiting_acceptance")
        for (status in arrayOf<String>("waiting_runner", "recovery_queued", "integration_queued")) {
            other.put("status", status)
            assertEquals(IntentFlow.OverviewAttention.WAITING, flow.overviewAttention("demo"))
            assertEquals(
                AMBER.toLong(),
                requireNotNull(flow.overviewAttention("demo")).color.toLong(),
            )
        }
        other.put("status", "target_main_confirmed")
        assertEquals(
            R.drawable.ic_check_circle.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        other.put("status", "in_progress")
        assertEquals(
            R.drawable.ic_gear_six.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        assertEquals(BLUE.toLong(), requireNotNull(flow.overviewAttention("demo")).color.toLong())
        ticket.put("status", "implementation_needs_reply")
        assertEquals(
            R.drawable.ic_question.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        ticket.put("status", "waiting_acceptance")
        other.put("status", "implementation_needs_reply")
        assertEquals(
            R.drawable.ic_question.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        ticket.put("status", "handoff_blocked")
        assertEquals(
            R.drawable.ic_warning_circle.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )

        val navigation =
            JSONObject()
                .put("project_id", "demo")
                .put("overview_attention", "questions")
                .put("overview_waiting_acceptance", true)
        response.put("navigation", navigation)
        assertEquals(
            R.drawable.ic_check_circle.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        assertEquals(
            R.drawable.ic_warning_circle.toLong(),
            requireNotNull(flow.overviewAttention("elsewhere")).icon().toLong(),
        )
        navigation.put("overview_waiting_acceptance", false)
        assertEquals(
            R.drawable.ic_question.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        navigation.put("overview_attention", "working")
        assertEquals(
            R.drawable.ic_gear_six.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        navigation.put("overview_attention", "waiting")
        assertEquals(
            R.drawable.ic_clock.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        assertEquals(BLUE.toLong(), requireNotNull(flow.overviewAttention("demo")).color.toLong())
        navigation.put("overview_wait_yellow_at_ms", 1)
        assertEquals(AMBER.toLong(), requireNotNull(flow.overviewAttention("demo")).color.toLong())

        response.put("rows", JSONArray())
        response.put(
            "project_picker",
            JSONObject()
                .put("demo", JSONObject().put("overview_attention", "blocked"))
                .put(
                    "elsewhere",
                    JSONObject()
                        .put("overview_attention", "questions")
                        .put("overview_waiting_acceptance", true),
                )
                .put("empty", JSONObject().put("overview_attention", JSONObject.NULL)),
        )
        assertEquals(
            R.drawable.ic_warning_circle.toLong(),
            requireNotNull(flow.overviewAttention("demo")).icon().toLong(),
        )
        assertEquals(
            R.drawable.ic_check_circle.toLong(),
            requireNotNull(flow.overviewAttention("elsewhere")).icon().toLong(),
        )
        assertNull(flow.overviewAttention("empty"))
    }
}
