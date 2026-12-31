package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OpenCodeWorkingDotsTest {
    private fun run(state: String = "accepted", phase: String = "running") =
        JSONObject()
            .put("id", "run")
            .put("state", state)
            .put("agent_progress", JSONObject().put("phase", phase))

    private fun question(revision: Long = 2) =
        JSONObject()
            .put("id", "q")
            .put("command_id", "run")
            .put("state", "pending")
            .put("revision", revision)

    private fun flow(
        questions: List<JSONObject> = emptyList(),
        sessionKind: String? = null,
    ): IntentFlow {
        val snapshot = JSONObject().put("questions", JSONArray(questions))
        if (sessionKind != null)
            snapshot.put(
                "session_states",
                JSONObject().put("run", JSONObject().put("kind", sessionKind)),
            )
        return IntentFlow(snapshot)
    }

    @Test
    fun terminalAndInterruptedRunsStopUnlessANewPromptIsAlreadyInProgress() {
        assertFalse(
            OpenCodeWorkingDots.isWorking(flow(), run("succeeded"), false, null, emptySet(), false)
        )
        assertFalse(
            OpenCodeWorkingDots.isWorking(
                flow(),
                run(phase = "interrupted"),
                false,
                null,
                emptySet(),
                false,
            )
        )
        assertTrue(
            OpenCodeWorkingDots.isWorking(flow(), run("succeeded"), false, null, emptySet(), true)
        )
        assertTrue(
            OpenCodeWorkingDots.isWorking(
                flow(),
                run(phase = "finalizing"),
                false,
                null,
                emptySet(),
                false,
            )
        )
    }

    @Test
    fun unansweredQuestionStopsTheWaveAndOnlyTheSameRevisionPendingAnswerResumesIt() {
        val flow = flow(listOf(question()))
        assertFalse(OpenCodeWorkingDots.isWorking(flow, run(), false, null, emptySet(), false))
        assertTrue(OpenCodeWorkingDots.isWorking(flow, run(), false, null, setOf("q:2"), false))
        assertFalse(OpenCodeWorkingDots.isWorking(flow, run(), false, null, setOf("q:1"), false))
        val pending =
            JSONObject()
                .put("path", "/v1/questions/q/answer")
                .put("body", JSONObject().put("expected_revision", 2))
        assertTrue(OpenCodeWorkingDots.isWorking(flow, run(), false, pending, emptySet(), false))
        pending.getJSONObject("body").put("expected_revision", 1)
        assertFalse(OpenCodeWorkingDots.isWorking(flow, run(), false, pending, emptySet(), false))
    }

    @Test
    fun foreignAnsweredOrAutomationQuestionsDoNotStopTheActiveRun() {
        val foreign = question().put("command_id", "other")
        val answered = question().put("state", "answered")
        val automatic = question().put("orchestration_note", "automation pending")
        assertTrue(
            OpenCodeWorkingDots.isWorking(
                flow(listOf(foreign, answered, automatic)),
                run(),
                false,
                null,
                emptySet(),
                false,
            )
        )
        assertFalse(
            OpenCodeWorkingDots.isWorking(
                flow(listOf(question().put("state", "rejected"))),
                run(),
                false,
                null,
                emptySet(),
                false,
            )
        )
    }

    @Test
    fun sharedSnapshotStateKeepsWorkingAndQueuedActiveButStopsForUserInput() {
        assertTrue(
            OpenCodeWorkingDots.isWorking(
                flow(sessionKind = "working"),
                run(),
                false,
                null,
                emptySet(),
                false,
            )
        )
        assertTrue(
            OpenCodeWorkingDots.isWorking(
                flow(sessionKind = "waiting_turn"),
                run(),
                false,
                null,
                emptySet(),
                false,
            )
        )
        assertFalse(
            OpenCodeWorkingDots.isWorking(
                flow(sessionKind = "needs_input"),
                run(),
                false,
                null,
                emptySet(),
                false,
            )
        )
        assertTrue(
            OpenCodeWorkingDots.isWorking(
                flow(sessionKind = "waiting_turn"),
                run(),
                false,
                null,
                emptySet(),
                true,
            )
        )
    }

    @Test
    fun waveRetainsDesktopTimingTrailGeometryAndScaledWidth() {
        val start = OpenCodeWorkingDots.frame(0, true, 96f, 14f, 1f)
        assertEquals(8, start.size)
        assertEquals(OpenCodeWorkingDots.Dot(14f, 7f, 4f, 0xff7597f4.toInt()), start[0])
        assertEquals(1.5f, start[1].radius)
        val next = OpenCodeWorkingDots.frame(50, true, 96f, 14f, 1f)
        assertEquals(0xff5672c1.toInt(), next[0].color)
        assertEquals(0xff7597f4.toInt(), next[1].color)
        val reverse = OpenCodeWorkingDots.frame(870, true, 96f, 14f, 1f)
        assertEquals(0xff7597f4.toInt(), reverse.last().color)
        assertEquals(start, OpenCodeWorkingDots.frame(1970, true, 96f, 14f, 1f))
        val narrow = OpenCodeWorkingDots.frame(0, true, 64f, 14f, 1f)
        assertEquals(14f * 2 / 3, narrow[0].x, 0.0001f)
        assertEquals(4f * 2 / 3, narrow[0].radius, 0.0001f)
    }

    @Test
    fun inactiveWaveHasNoMovingOrLitDots() {
        val first = OpenCodeWorkingDots.frame(0, false, 96f, 14f, 1f)
        assertEquals(first, OpenCodeWorkingDots.frame(100_000, false, 96f, 14f, 1f))
        assertTrue(first.all { it.radius == 1.5f && it.color == 0xff304066.toInt() })
    }
}
