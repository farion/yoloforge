package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.PURPLE
import dev.yoloforge.mobile.FactoryStyle.RED
import dev.yoloforge.mobile.FactoryStyle.labeledStatusIcon
import dev.yoloforge.mobile.FactoryStyle.statusIcon
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.function.ThrowingRunnable

class IntentCanonicalStateTest {
    @Test
    fun candidateAndReplyDoNotInheritThePreviousTurnOrItsOfflineRunner() {
        val old =
            JSONObject()
                .put("id", "old")
                .put("state", "accepted")
                .put("runner_id", "offline")
                .put(
                    "agent_progress",
                    JSONObject().put("phase", "finalizing").put("summary", "Alter Abschluss"),
                )
        val flow =
            IntentFlow(
                JSONObject()
                    .put("commands", JSONArray().put(old))
                    .put(
                        "runners",
                        JSONArray()
                            .put(JSONObject().put("id", "offline").put("connection", "unreachable")),
                    )
            )
        val ticket = JSONObject().put("execution_command", "old").put("state_changed_unix_ms", 1)
        for ((state, color) in
            listOf(
                IntentState.IntegrationCheckQueued to AMBER,
                IntentState.IntegrationCheckRunning to BLUE,
                IntentState.IntegrationRepairRunning to BLUE,
                IntentState.ValidationNeedsReply to PURPLE,
            )) {
            ticket.put("status", state.code)
            assertEquals(IntentFlow.VALIDATION, flow.stage(ticket))
            assertEquals(state.label(true), flow.presentation(ticket).label)
            assertEquals(color, flow.presentation(ticket).color)
            assertEquals(state.explanation(true), flow.statusDescription(ticket))
        }
    }

    @Test
    fun actualFailuresAreRedAndTheirTooltipKeepsTheConcreteCause() {
        val flow = IntentFlow(JSONObject())
        for (state in
            mutableListOf<IntentState>(
                IntentState.McpProblem,
                IntentState.ModelProblem,
                IntentState.RunnerIncompatible,
                IntentState.StorageFull,
                IntentState.PermissionDenied,
                IntentState.InternalFailure,
                IntentState.ValidationGitFailure,
                IntentState.ValidationReviewFailed,
            )) {
            val ticket =
                JSONObject()
                    .put("status", state.code)
                    .put("routing_note", "Konkreter Fehler: Zugriff auf /work wurde verweigert.")
            assertEquals(RED.toLong(), IntentFlow.intentColor(ticket).toLong())
            assertEquals(
                "Konkreter Fehler: Zugriff auf /work wurde verweigert.",
                flow.statusDescription(ticket),
            )
            ticket.remove("routing_note")
            assertFalse(requireNotNull(flow.statusDescription(ticket)).isBlank())
            assertFalse(state.explanation(false).isBlank())
        }
        val completed =
            JSONObject()
                .put("status", "waiting_acceptance")
                .put("routing_note", "Alter Fehler darf die Abnahme nicht erklären.")
        assertEquals(
            IntentState.WaitingAcceptance.explanation(true),
            flow.statusDescription(completed),
        )
        assertEquals(PURPLE.toLong(), IntentFlow.intentColor(completed).toLong())
    }

    @Test
    fun removedStateAliasesAreRejected() {
        for (removed in
            arrayOf<String>(
                "blocked",
                "target_main_blocked",
                "discussion_uncertain",
                "implementation_uncertain",
            )) {
            assertThrows<IllegalArgumentException>(
                IllegalArgumentException::class.java,
                ThrowingRunnable { IntentState.parse(removed) },
            )
        }
    }

    @Test
    fun incompatibleServersAndUnknownOrMissingStatesFailClosed() {
        val snapshot = JSONObject().put("tickets", JSONArray())
        assertIncompatible(snapshot)
        snapshot.put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
        IntentFlow.validate(snapshot)
        snapshot.put("tickets", JSONArray().put(JSONObject().put("status", "future_state")))
        assertIncompatible(snapshot)
        snapshot.put("tickets", JSONArray().put(JSONObject()))
        assertIncompatible(snapshot)
        for (state in IntentState.values()) {
            snapshot.put("tickets", JSONArray().put(JSONObject().put("status", state.code)))
            IntentFlow.validate(snapshot)
        }
    }

    @Test
    fun oldProblemStopsRequiringAttentionWhenCanonicalBlockerIsResolved() {
        val ticket =
            JSONObject().put("id", "intent").put("project_id", "p").put("execution_command", "run")
        val problem = JSONObject().put("ticket_id", "intent").put("command_id", "run")
        val snapshot =
            JSONObject()
                .put("tickets", JSONArray().put(ticket))
                .put("projects", JSONArray().put(JSONObject().put("id", "p")))
        val flow = IntentFlow(snapshot)
        for (note in
            arrayOf<String>(
                "",
                "arbitrary explanation",
                "Diskussion offen",
                "Reviewer: Validierung blockiert",
            )) {
            ticket.put("routing_note", note)
            for (state in IntentState.values()) {
                ticket.put("status", state.code)
                val relevant =
                    state == IntentState.RecoveryQueued ||
                        state.requiresAttention() &&
                            ("in_progress" == state.lifecycle ||
                                "recovery_queued" == state.lifecycle)
                assertEquals(state.code, relevant, flow.problemOpen(problem))
                assertEquals(state.code, state.requiresAttention(), flow.attention(ticket) < 2)
            }
            val statuses =
                arrayOf<String?>(
                    "target_main_pending",
                    "integration_queued",
                    "snapshot_retry",
                    "in_progress",
                    "recovery_queued",
                    "handoff_blocked",
                )
            val expected = booleanArrayOf(false, false, false, false, true, true)
            for (i in statuses.indices) {
                ticket.put("status", statuses[i])
                assertEquals(statuses[i], expected[i], flow.problemOpen(problem))
            }
        }
        ticket.put("status", "target_main_pending")
        problem.put("command_id", "old-run")
        assertFalse(flow.problemOpen(problem))
        problem.put("command_id", "run")
        snapshot.put(
            "draft_resets",
            JSONArray().put(JSONObject().put("ticket_id", "intent").put("command_id", "run")),
        )
        assertFalse(flow.problemOpen(problem))
        snapshot.remove("draft_resets")
        snapshot.put("projects", JSONArray())
        assertFalse(IntentFlow(snapshot).problemOpen(problem))
        snapshot.put("tickets", JSONArray())
        assertFalse(IntentFlow(snapshot).problemOpen(problem))
    }

    @Test
    fun everyIntentUsesCanonicalToneForStatusPillsCardsAndConversation() {
        val flow = IntentFlow(JSONObject())
        for (state in IntentState.values()) {
            val ticket = JSONObject().put("status", state.code)
            val expected =
                when (state.pillStatus()) {
                    "inactive" -> MUTED
                    "ready" -> GREEN
                    "working" -> BLUE
                    "technical" -> if (state.waitYellowAfterMs < 0) BLUE else AMBER
                    "user" -> PURPLE
                    "error" -> RED
                    else -> throw AssertionError("Unsupported shared tone: " + state.tone())
                }
            assertEquals(state.code, expected.toLong(), IntentFlow.intentColor(ticket).toLong())
            assertEquals(state.code, expected.toLong(), pillColor(state.de).toLong())
            assertEquals(state.code, expected.toLong(), pillColor(state.en).toLong())
            assertEquals(
                state.code,
                expected.toLong(),
                flow.conversationColor(null, ticket).toLong(),
            )
            // Neither explanation nor either generated translation controls the color.
            ticket.put("routing_note", "Fehlgeschlagen Antwort blockiert")
            assertEquals(state.code, expected.toLong(), IntentFlow.intentColor(ticket).toLong())
            assertEquals(state.label(true), flow.status(ticket))
            assertEquals(
                state.code,
                expected.toLong(),
                flow.conversationColor(null, ticket).toLong(),
            )
        }
        assertEquals(
            PURPLE.toLong(),
            IntentFlow.intentColor(JSONObject().put("status", "implementation_needs_reply"))
                .toLong(),
        )
        assertEquals(
            GREEN.toLong(),
            IntentFlow.intentColor(JSONObject().put("status", "discussion_closed")).toLong(),
        )
        // Historical executions retain their separate technical status palette.
        val completedRun = JSONObject().put("id", "historical").put("state", "succeeded")
        assertEquals(
            pillColor("Fertig").toLong(),
            flow.conversationColor(completedRun, null).toLong(),
        )
    }

    @Test
    fun sixPillMeaningsAndIconsAreIndependentOfNativeContent() {
        assertEquals(AMBER.toLong(), IntentFlow.color("Runner offline").toLong())
        assertEquals(-0xb41ac, AMBER.toLong())
        assertEquals(-0x4b7015, PURPLE.toLong())
        assertEquals(PURPLE.toLong(), IntentFlow.color("Antwort erforderlich").toLong())
        assertEquals(PURPLE.toLong(), IntentFlow.color("Wartet auf Abnahme").toLong())
        assertEquals(PURPLE.toLong(), IntentFlow.color("Wartet auf Eingabe").toLong())
        assertEquals(AMBER.toLong(), IntentFlow.color("Wartet auf Runner").toLong())
        assertEquals(
            AMBER.toLong(),
            IntentFlow.color("Antwort gespeichert – wartet auf OpenCode").toLong(),
        )
        val colors = intArrayOf(GREEN, BLUE, AMBER, PURPLE, RED, MUTED)
        val icons =
            intArrayOf(
                R.drawable.ic_check_circle,
                R.drawable.ic_gear_six,
                R.drawable.ic_clock,
                R.drawable.ic_question,
                R.drawable.ic_warning_circle,
                R.drawable.ic_minus,
            )
        for (i in colors.indices) assertEquals(icons[i].toLong(), statusIcon(colors[i]).toLong())
        assertEquals(
            R.drawable.ic_check_circle.toLong(),
            labeledStatusIcon("Wartet auf Abnahme", PURPLE).toLong(),
        )
        assertEquals(
            R.drawable.ic_check_circle.toLong(),
            labeledStatusIcon("Waiting for acceptance", PURPLE).toLong(),
        )
        assertEquals(
            R.drawable.ic_question.toLong(),
            labeledStatusIcon("Braucht Antwort", PURPLE).toLong(),
        )
    }

    private fun assertIncompatible(snapshot: JSONObject?) {
        try {
            IntentFlow.validate(snapshot)
            fail("Incompatible state accepted")
        } catch (expected: IntentFlow.IncompatibleServer) {
            assertTrue(requireNotNull(expected.message).contains(IntentState.CAPABILITY))
        }
    }
}
